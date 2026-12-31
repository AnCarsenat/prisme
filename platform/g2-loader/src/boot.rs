//! Starting HP's boot image the way the boot ROM does, from NAND, with the FCB's page layout.
//!
//! For one of HP's images ([`crate::config::FwRef`]: first page and pages, from HP's FCB):
//!
//! 1. the DBBT's bad blocks ([`load_dbbt`]: the first copy of the search area that decodes;
//!    none found = no bad block, as the ROM);
//! 2. the image's first page (bad blocks skipped), which must decode, and its headers
//!    ([`crate::image::plan`]);
//! 3. its DCD validated in full, then run ([`crate::dcd`]): the DRAM controller is set up by
//!    HP's own commands, as the ROM would;
//! 4. `length` bytes copied to `start`, page by page, skipping the DBBT's bad blocks; every page
//!    must decode (an erased page reads 0xFF, as from the BCH engine);
//! 5. the entry, for the firmware to jump to in the ROM's CPU state.
//!
//! Any failure returns an error before the jump; the caller tries HP's other image, then lets
//! the ROM boot it ([`crate::config::HpStart`]). Nothing here writes NAND: the [`Nand`] trait
//! has one method, a raw page read.

use crate::bch::Bch;
use crate::config::{Config, FwRef, CHIP_PAGES};
use crate::dcd::{self, Bus, DcdError};
use crate::image::{self, ImageError};
use crate::page::{self, Layout, Status, DATA, META_MAX, RAW};

/// A NAND that can be read, raw: data then spare, as stored. Nothing else.
pub trait Nand {
    /// Reads raw page `page` into `raw`; `false` when the controller did not deliver it.
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool;

    /// Why the last [`Nand::read_raw`] returned `false`: one of [`outcome::BUSY`] ..
    /// [`outcome::BUSY_AFTER`] (the breadcrumb's evidence).
    fn fault(&self) -> u32 {
        outcome::BUSY
    }

    /// A hint: `page` is the next one the caller will read (the boot menu's load,
    /// `osimage::load_with`), so a reader may start reading it now ([`crate::gpmi::Ahead`]).
    /// Nothing by default: every read is then made when asked.
    fn prefetch(&mut self, _page: u32) {}
}

/// How far a read of the NAND reader's proof got (the self-test, or a RAM test's proof on HP's
/// firmware 1): the breadcrumb's sub-codes `0x31..0x38` (`0x30 |` the outcome; decoded by
/// `tools/g2/install/crumbs.py`). Ordered by progress: a larger outcome got further.
pub mod outcome {
    /// Not tried.
    pub const NONE: u32 = 0;
    /// The controller stayed busy at a command or address cycle (its clock, or its reset).
    pub const BUSY: u32 = 1;
    /// The chip never said ready after READSTART (its ready/busy line, or the chip itself).
    pub const NOT_READY: u32 = 2;
    /// No data came (the controller's data FIFO stayed empty).
    pub const NO_DATA: u32 = 3;
    /// The controller stayed busy after the data.
    pub const BUSY_AFTER: u32 = 4;
    /// The page was read but does not decode (wrong bytes, or a wrong layout).
    pub const UNCORRECTABLE: u32 = 5;
    /// The page was read and is erased (all ones: also what a bus that reads nothing gives).
    pub const ERASED: u32 = 6;
    /// The page decodes but is not the one expected (not the loader's own page; no IVT in HP's).
    pub const MISMATCH: u32 = 7;
    /// The page is outside the chip.
    pub const RANGE: u32 = 8;
    /// The APBH-DMA reported an error on the page's chain (`crate::gpmi`). Out of the progress
    /// order. (9 was #99's "FIFO kept bytes" of the programmed-I/O reader.)
    pub const DMA_ERROR: u32 = 9;
}

/// The outcome of a read that failed with `e` (`nand`'s [`Nand::fault`] for a read the controller
/// did not deliver).
pub fn outcome_of<N: Nand>(nand: &N, e: BootError) -> u32 {
    match e {
        BootError::Read(_) => nand.fault(),
        BootError::Uncorrectable(_) => outcome::UNCORRECTABLE,
        BootError::Range => outcome::RANGE,
        _ => outcome::MISMATCH,
    }
}

/// The IVT's tag, its first byte (at offset 0x400 of an i.MX boot image's first page).
pub const IVT_TAG: u8 = 0xD1;
/// Where the IVT is in an image's first page.
pub const IVT_OFFSET: usize = 0x400;

/// Where the image is copied (DRAM).
pub trait Memory {
    /// Copies `data` to `addr` (inside the plan's destination, checked by the caller).
    fn copy_to(&mut self, addr: u32, data: &[u8]);
}

/// Bad blocks listed by the DBBT, at most this many.
pub const MAX_BAD: usize = 32;

/// The DBBT's bad blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadBlocks {
    pub n: usize,
    pub list: [u32; MAX_BAD],
}

impl BadBlocks {
    /// None.
    pub const NONE: BadBlocks = BadBlocks { n: 0, list: [0; MAX_BAD] };
    /// `block` is listed.
    pub fn contains(&self, block: u32) -> bool {
        self.list[..self.n].contains(&block)
    }
}

/// Why HP's image could not be started from NAND by the loader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootError {
    /// The controller did not deliver a page.
    Read(u32),
    /// A page did not decode.
    Uncorrectable(u32),
    /// The DBBT lists more bad blocks than the loader keeps.
    Dbbt,
    /// The image runs past the chip.
    Range,
    Image(ImageError),
    Dcd(DcdError),
    /// The boot menu's image: not where the configuration says, or not the one it names (its
    /// hash).
    Menu,
}

/// A page reader with its buffers. `raw` first in a C layout aligned to 8: the DMA writes the raw
/// page there (`crate::gpmi`), word aligned.
#[repr(C, align(8))]
pub struct Reader {
    pub raw: [u8; RAW],
    pub layout: Layout,
    pub bch: Bch,
    pub payload: [u8; DATA],
    pub meta: [u8; META_MAX],
    pub ppb: u32,
}

impl Reader {
    /// A reader for `cfg`'s layout (the configuration was checked: t ≤ 4). Inlined: built in
    /// place in the caller's frame (one copy of its ~6 KiB on the loader's stack, not two).
    #[inline(always)]
    pub fn new(cfg: &Config) -> Option<Reader> {
        Some(Reader {
            layout: cfg.layout(),
            bch: Bch::new(cfg.ecc_t)?,
            raw: [0; RAW],
            payload: [0; DATA],
            meta: [0; META_MAX],
            ppb: cfg.pages_per_block,
        })
    }

    /// Reads and decodes `page` into `self.payload`.
    pub fn read<N: Nand>(&mut self, nand: &mut N, page: u32) -> Result<Status, BootError> {
        if page >= CHIP_PAGES {
            return Err(BootError::Range);
        }
        if !nand.read_raw(page, &mut self.raw) {
            return Err(BootError::Read(page));
        }
        let st = page::decode(&self.layout, &self.bch, &mut self.raw, &mut self.payload, &mut self.meta);
        if st.usable() {
            Ok(st)
        } else {
            Err(BootError::Uncorrectable(page))
        }
    }

    /// [`Reader::read`] for the boot menu's load: the decode by `fast` if given
    /// ([`page::Fast`]: the same result, faster for a clean page), and `next` passed to the
    /// NAND's [`Nand::prefetch`] as soon as this page came (before the decode). (Apart from
    /// `read`, which the first stage uses as RAM-tested.)
    pub fn read_with<N: Nand>(
        &mut self,
        nand: &mut N,
        page: u32,
        fast: Option<&page::Fast>,
        next: Option<u32>,
    ) -> Result<Status, BootError> {
        if page >= CHIP_PAGES {
            return Err(BootError::Range);
        }
        if !nand.read_raw(page, &mut self.raw) {
            return Err(BootError::Read(page));
        }
        if let Some(n) = next.filter(|n| *n < CHIP_PAGES) {
            nand.prefetch(n);
        }
        let st = match fast {
            Some(f) => f.decode(&self.layout, &self.bch, &mut self.raw, &mut self.payload, &mut self.meta),
            None => page::decode(&self.layout, &self.bch, &mut self.raw, &mut self.payload, &mut self.meta),
        };
        if st.usable() {
            Ok(st)
        } else {
            Err(BootError::Uncorrectable(page))
        }
    }

    /// The first page at or after `page` that is not in a bad block.
    pub fn next_good(&self, mut page: u32, bad: &BadBlocks) -> u32 {
        // ppb is 64 (`Config::check`): shifts, no division.
        let shift = self.ppb.trailing_zeros();
        while page < CHIP_PAGES && bad.contains(page >> shift) {
            page = ((page >> shift) + 1) << shift;
        }
        page
    }
}

fn le32(b: &[u8], at: usize) -> u32 {
    // One bounds check, not four (the first stage's 9 pages).
    let w: [u8; 4] = b[at..at + 4].try_into().unwrap_or([0; 4]);
    u32::from_le_bytes(w)
}

/// `"DBBT"` as a little-endian word.
pub const DBBT_FINGERPRINT: u32 = 0x5442_4244;

/// The DBBT's bad-block list: the first copy in the search area whose header decodes (its list
/// 4 pages after it, U-Boot `fill_dbbt_data`); no copy = no bad block.
pub fn load_dbbt<N: Nand>(cfg: &Config, r: &mut Reader, nand: &mut N) -> Result<BadBlocks, BootError> {
    for k in 0..cfg.dbbt_copies {
        let page = cfg.dbbt_start + k * cfg.dbbt_stride;
        match r.read(nand, page) {
            Ok(Status::Erased) | Err(_) => continue,
            Ok(_) => {}
        }
        if le32(&r.payload, 4) != DBBT_FINGERPRINT {
            continue;
        }
        if le32(&r.payload, 16) == 0 {
            return Ok(BadBlocks::NONE);
        }
        match r.read(nand, page + 4) {
            Ok(Status::Erased) | Err(_) => continue,
            Ok(_) => {}
        }
        let n = le32(&r.payload, 4) as usize;
        if n > MAX_BAD {
            return Err(BootError::Dbbt);
        }
        let mut bad = BadBlocks::NONE;
        for (i, b) in bad.list.iter_mut().take(n).enumerate() {
            *b = le32(&r.payload, 8 + 4 * i);
        }
        bad.n = n;
        return Ok(bad);
    }
    Ok(BadBlocks::NONE)
}

/// Reads the first page of HP's image `fw` (bad blocks skipped) and checks its headers and its
/// DCD's commands (not run): the plan, and the DCD's counts (`None`: no DCD).
#[inline(never)]
pub fn first_page<N: Nand>(
    fw: FwRef,
    r: &mut Reader,
    nand: &mut N,
    bad: &BadBlocks,
) -> Result<(image::Plan, Option<dcd::Summary>), BootError> {
    let p = r.next_good(fw.start, bad);
    r.read(nand, p)?;
    let plan = image::plan(&r.payload, fw.pages).map_err(BootError::Image)?;
    let summary = match plan.dcd {
        Some((at, len)) => Some(dcd::validate(&r.payload[at..at + len]).map_err(BootError::Dcd)?),
        None => None,
    };
    Ok((plan, summary))
}

/// Copies HP's image `fw` (`plan` from [`first_page`]) to `plan.start`, page by page from its
/// first, skipping bad blocks; every page must decode. Returns the entry.
#[inline(never)]
pub fn copy<N: Nand>(
    fw: FwRef,
    plan: &image::Plan,
    r: &mut Reader,
    nand: &mut N,
    mem: &mut dyn Memory,
    bad: &BadBlocks,
) -> Result<u32, BootError> {
    let pages = image::pages_of(plan.length, DATA);
    let mut left = plan.length as usize;
    let mut addr = plan.start;
    let mut p = r.next_good(fw.start, bad);
    for k in 0..pages {
        if k > 0 {
            p = r.next_good(p + 1, bad);
        }
        r.read(nand, p)?;
        let n = left.min(DATA);
        mem.copy_to(addr, &r.payload[..n]);
        left -= n;
        addr = addr.wrapping_add(n as u32);
    }
    Ok(plan.entry)
}

/// Loads HP's image `fw` as the ROM would (steps 2 to 4 of the module docs) and returns its
/// entry: [`first_page`], the DCD run on `bus` (polls of a check without a count bounded by
/// `limit`), [`copy`].
#[inline(never)]
pub fn load<N: Nand, B: Bus + Memory>(
    fw: FwRef,
    r: &mut Reader,
    nand: &mut N,
    bus: &mut B,
    bad: &BadBlocks,
    limit: u32,
) -> Result<u32, BootError> {
    let (plan, _) = first_page(fw, r, nand, bad)?;
    if let Some((at, len)) = plan.dcd {
        // The first page is still in the reader's buffer.
        dcd::execute(&r.payload[at..at + len], bus, limit).map_err(BootError::Dcd)?;
    }
    copy(fw, &plan, r, nand, bus, bad)
}

/// The NAND reader's proof on the device: page 1 of one of the four FCB blocks (where the ROM
/// found the loader) decodes to the loader's own first page, as loaded by the ROM. Returns that
/// block. Run before any of HP's pages is trusted.
///
/// Returns the block, or the furthest [`outcome`] any of the four reads got.
pub fn self_test<N: Nand>(cfg: &Config, r: &mut Reader, nand: &mut N, own: &[u8; DATA]) -> Result<u32, u32> {
    let mut best = outcome::NONE;
    for k in 0..4u32 {
        let o = match r.read(nand, k * cfg.pages_per_block + 1) {
            Ok(Status::Clean | Status::Corrected(_)) if r.payload == *own => return Ok(k),
            Ok(Status::Erased) => outcome::ERASED,
            Ok(_) => outcome::MISMATCH,
            Err(e) => outcome_of(nand, e),
        };
        best = best.max(o);
    }
    Err(best)
}

/// The NAND reader's proof in a RAM test (the loader is not in the NAND then): HP's firmware 1's
/// first page decodes (clean or corrected) and holds an IVT's tag at 0x400. Block 0, or the
/// [`outcome`].
pub fn prove_on_hp<N: Nand>(cfg: &Config, r: &mut Reader, nand: &mut N) -> Result<u32, u32> {
    match r.read(nand, cfg.fw[0].start) {
        Ok(Status::Clean | Status::Corrected(_)) if r.payload[IVT_OFFSET] == IVT_TAG => Ok(0),
        Ok(Status::Erased) => Err(outcome::ERASED),
        Ok(_) => Err(outcome::MISMATCH),
        Err(e) => Err(outcome_of(nand, e)),
    }
}

// --- The boot menu's image (the second stage, phase 4b) -------------------------------------------

/// Where the boot menu's image runs (its boot data `start`; `platform/g2-loader/firmware/menu.x`):
/// DRAM, below the framebuffer (`display::FB`), away from where HP's images load.
pub const MENU_BASE: u32 = 0x8E00_0000;
/// Its largest size: 48 pages (the rest of a 64-page block after the loader).
pub const MENU_MAX_PAGES: u32 = 48;

/// The FNV-1a hash's start value.
pub const FNV_INIT: u32 = 0x811C_9DC5;

/// FNV-1a (32 bits) of `data`, continuing from `h` ([`FNV_INIT`] at first): the menu image's
/// identity in the configuration block (ECC already guards against bit errors; this ties the
/// second stage to the first stage it was installed with).
pub fn fnv1a(mut h: u32, data: &[u8]) -> u32 {
    for b in data {
        h = (h ^ u32::from(*b)).wrapping_mul(0x0100_0193);
    }
    h
}

/// A memory that hashes what is copied through it.
struct Hashing<'a> {
    inner: &'a mut dyn Memory,
    h: u32,
}

impl Memory for Hashing<'_> {
    fn copy_to(&mut self, addr: u32, data: &[u8]) {
        self.h = fnv1a(self.h, data);
        self.inner.copy_to(addr, data)
    }
}

/// Loads the boot menu's image from `block` (where the self-test found the loader) as HP's
/// are loaded ([`load`]: headers, its DCD (Pr1sme's DRAM set-up) under the ROM's rules, the
/// copy), and checks it is the one the configuration names: loaded at [`MENU_BASE`], exactly
/// `pages` whole pages, the same hash. Returns its entry.
pub fn load_menu<N: Nand, B: Bus + Memory>(
    cfg: &Config,
    block: u32,
    r: &mut Reader,
    nand: &mut N,
    bus: &mut B,
    limit: u32,
) -> Result<u32, BootError> {
    let m = cfg.menu.ok_or(BootError::Menu)?;
    let fw = FwRef { start: block * cfg.pages_per_block + m.page, pages: m.pages };
    // A local, not a reference to the constant: no 132-byte table in the first stage's image.
    let none = BadBlocks::NONE;
    let (plan, _) = first_page(fw, r, nand, &none)?;
    if plan.start != MENU_BASE || plan.length != m.pages * DATA as u32 {
        return Err(BootError::Menu);
    }
    if let Some((at, len)) = plan.dcd {
        // The first page is still in the reader's buffer (as in `load`).
        dcd::execute(&r.payload[at..at + len], bus, limit).map_err(BootError::Dcd)?;
    }
    let mut h = Hashing { inner: bus, h: FNV_INIT };
    let entry = copy(fw, &plan, r, nand, &mut h, &none)?;
    if h.h != m.hash {
        return Err(BootError::Menu);
    }
    Ok(entry)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::config::tests::g2;
    use crate::dcd::tests::{dcd as mkdcd, Rec};
    use crate::image::tests::first_page;
    use prisme_g2_layout::geometry::{encode_page, Geometry};
    use std::collections::BTreeMap;

    /// A chip in memory (raw pages; missing pages read erased), counting reads.
    #[derive(Default)]
    pub struct Chip {
        pub pages: BTreeMap<u32, Vec<u8>>,
        pub reads: Vec<u32>,
        pub dead: bool,
    }
    impl Nand for Chip {
        fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
            self.reads.push(page);
            if self.dead {
                return false;
            }
            match self.pages.get(&page) {
                Some(p) => raw.copy_from_slice(p),
                None => raw.fill(0xff),
            }
            true
        }
    }

    pub fn geo() -> Geometry {
        Geometry { meta: 36, data0: 512, datan: 512, ecc0: 4, eccn: 4, nblocks: 3, gf: 13, bbm_swap: Some((1992, 4)) }
    }

    /// Encodes a payload page with HP's layout (metadata 0xFF).
    pub fn enc(payload: &[u8]) -> Vec<u8> {
        let g = geo();
        let mut p = payload.to_vec();
        p.resize(2048, 0xff);
        encode_page(&g, &g.codes().unwrap(), &[0xff; 36], &p, RAW)
    }

    /// Puts an image (bytes) at `start`, skipping `bad` blocks; returns the pages used.
    pub fn put_image(chip: &mut Chip, start: u32, img: &[u8], bad: &[u32]) -> Vec<u32> {
        let mut used = vec![];
        let mut p = start;
        for chunk in img.chunks(2048) {
            while bad.contains(&(p / 64)) {
                p = (p / 64 + 1) * 64;
            }
            chip.pages.insert(p, enc(chunk));
            used.push(p);
            p += 1;
        }
        used
    }

    /// The DBBT at page 256 listing `bad`.
    pub fn put_dbbt(chip: &mut Chip, bad: &[u32]) {
        let mut h = vec![0u8; 2048];
        h[4..8].copy_from_slice(&DBBT_FINGERPRINT.to_le_bytes());
        h[8..12].copy_from_slice(&0x0100_0000u32.to_le_bytes());
        h[16..20].copy_from_slice(&u32::from(!bad.is_empty()).to_le_bytes());
        chip.pages.insert(256, enc(&h));
        let mut l = vec![0u8; 2048];
        l[4..8].copy_from_slice(&(bad.len() as u32).to_le_bytes());
        for (i, b) in bad.iter().enumerate() {
            l[8 + 4 * i..12 + 4 * i].copy_from_slice(&b.to_le_bytes());
        }
        chip.pages.insert(260, enc(&l));
    }

    /// An HP-shaped image of `len` bytes with `dcd`, the rest a pattern.
    pub fn hp_image(len: usize, dcd: &[u8], seed: u8) -> Vec<u8> {
        let mut img = first_page(len as u32, dcd);
        img.resize(len, 0);
        for (i, b) in img.iter_mut().enumerate().skip(2048) {
            *b = (i as u8).wrapping_mul(seed) ^ (i >> 11) as u8;
        }
        img
    }

    struct Ram {
        bus: Rec,
        mem: BTreeMap<u32, u8>,
    }
    impl Bus for Ram {
        fn read(&mut self, a: u32, w: u8) -> u32 {
            self.bus.read(a, w)
        }
        fn write(&mut self, a: u32, w: u8, v: u32) {
            self.bus.write(a, w, v)
        }
    }
    impl Memory for Ram {
        fn copy_to(&mut self, addr: u32, data: &[u8]) {
            for (i, b) in data.iter().enumerate() {
                self.mem.insert(addr + i as u32, *b);
            }
        }
    }
    fn ram() -> Ram {
        Ram { bus: Rec::default(), mem: BTreeMap::new() }
    }
    fn copied(r: &Ram, start: u32, len: usize) -> Vec<u8> {
        (0..len).map(|i| *r.mem.get(&(start + i as u32)).unwrap_or(&0xEE)).collect()
    }

    #[test]
    fn loads_an_image_across_a_bad_block_with_bit_errors() {
        let cfg = g2();
        let d = mkdcd(&[(0xCC, 4, &[0x020C_4068, 0xffff_ffff]), (0xCF, 4, &[0x021B_001C, 0x4000])]);
        let img = hp_image(100 * 2048 + 777, &d, 3);
        let mut chip = Chip::default();
        put_dbbt(&mut chip, &[13, 2018]);
        let used = put_image(&mut chip, 768, &img, &[13]);
        assert!(used.contains(&(14 * 64)) && !used.iter().any(|p| p / 64 == 13));
        // Bit errors in two pages (≤ 4 per block).
        for (p, b) in [(used[0], 5usize), (used[70], 1000), (used[70], 2070)] {
            chip.pages.get_mut(&p).unwrap()[b] ^= 0x41;
        }
        let mut r = Reader::new(&cfg).unwrap();
        let bad = load_dbbt(&cfg, &mut r, &mut chip).unwrap();
        assert_eq!(&bad.list[..bad.n], &[13, 2018]);
        let mut m = ram();
        let entry = load(cfg.fw[0], &mut r, &mut chip, &mut m, &bad, 100).unwrap();
        assert_eq!(entry, 0x8000_0800);
        assert_eq!(copied(&m, 0x8000_0000, img.len()), img);
        assert!(!m.mem.contains_key(&(0x8000_0000 + img.len() as u32)), "nothing past the length");
        assert_eq!(m.bus.writes, vec![(0x020C_4068, 4, 0xffff_ffff)], "the DCD ran");
        assert!(!chip.reads.iter().any(|p| p / 64 == 13), "the bad block was never read");
    }

    #[test]
    fn every_failure_stops_before_the_jump() {
        let cfg = g2();
        let good_dcd = mkdcd(&[(0xCC, 4, &[0x020C_4068, 1])]);
        let mut r = Reader::new(&cfg).unwrap();
        // A DCD writing the SRC (the boot-mode registers): refused, nothing ran, nothing copied.
        let bad_dcd = mkdcd(&[(0xCC, 4, &[0x020C_4068, 1]), (0xCC, 4, &[0x020D_8044, 1 << 30])]);
        let mut chip = Chip::default();
        put_image(&mut chip, 768, &hp_image(4 * 2048, &bad_dcd, 1), &[]);
        let mut m = ram();
        let e = load(cfg.fw[0], &mut r, &mut chip, &mut m, &BadBlocks::NONE, 10);
        assert_eq!(e, Err(BootError::Dcd(DcdError::Address)));
        assert!(m.bus.writes.is_empty() && m.mem.is_empty());
        // An uncorrectable page in the middle.
        let mut chip = Chip::default();
        let used = put_image(&mut chip, 768, &hp_image(10 * 2048, &good_dcd, 2), &[]);
        for b in [100usize, 200, 300, 400, 500] {
            chip.pages.get_mut(&used[5]).unwrap()[b] ^= 1;
        }
        let mut m = ram();
        assert_eq!(
            load(cfg.fw[0], &mut r, &mut chip, &mut m, &BadBlocks::NONE, 10),
            Err(BootError::Uncorrectable(used[5]))
        );
        // An image longer than the FCB says.
        let mut chip = Chip::default();
        put_image(&mut chip, 4736, &hp_image(176 * 2048, &good_dcd, 2), &[]);
        let mut m = ram();
        assert_eq!(
            load(cfg.fw[1], &mut r, &mut chip, &mut m, &BadBlocks::NONE, 10),
            Err(BootError::Image(ImageError::Length))
        );
        // Nothing there (erased), and a controller that does not answer.
        let mut chip = Chip::default();
        let mut m = ram();
        assert_eq!(
            load(cfg.fw[0], &mut r, &mut chip, &mut m, &BadBlocks::NONE, 10),
            Err(BootError::Image(ImageError::NoIvt))
        );
        chip.dead = true;
        assert_eq!(load(cfg.fw[0], &mut r, &mut chip, &mut m, &BadBlocks::NONE, 10), Err(BootError::Read(768)));
        // A DBBT listing too many blocks.
        let mut chip = Chip::default();
        put_dbbt(&mut chip, &(100..140).collect::<Vec<u32>>());
        assert_eq!(load_dbbt(&cfg, &mut r, &mut chip), Err(BootError::Dbbt));
        // No DBBT at all: no bad block.
        let mut chip = Chip::default();
        assert_eq!(load_dbbt(&cfg, &mut r, &mut chip), Ok(BadBlocks::NONE));
    }

    #[test]
    fn the_self_test_finds_the_loader_and_rejects_a_mismatch() {
        let cfg = g2();
        let mut r = Reader::new(&cfg).unwrap();
        let own: Vec<u8> = (0..2048).map(|i| (i % 253) as u8).collect();
        let own_arr: [u8; 2048] = own.clone().try_into().unwrap();
        let mut chip = Chip::default();
        chip.pages.insert(2 * 64 + 1, enc(&own));
        assert_eq!(self_test(&cfg, &mut r, &mut chip, &own_arr), Ok(2));
        let mut other = own.clone();
        other[100] ^= 1;
        let mut chip = Chip::default();
        chip.pages.insert(1, enc(&other));
        assert_eq!(self_test(&cfg, &mut r, &mut chip, &own_arr), Err(outcome::MISMATCH), "decodes, another page");
        // Nothing there: erased; damaged beyond correction; a controller that does not deliver.
        let mut chip = Chip::default();
        assert_eq!(self_test(&cfg, &mut r, &mut chip, &own_arr), Err(outcome::ERASED));
        let mut chip = Chip::default();
        for k in 0..4 {
            let mut p = enc(&own);
            for b in [100usize, 200, 300, 400, 500] {
                p[b] ^= 1;
            }
            chip.pages.insert(k * 64 + 1, p);
        }
        assert_eq!(self_test(&cfg, &mut r, &mut chip, &own_arr), Err(outcome::UNCORRECTABLE));
        let mut chip = Chip { dead: true, ..Default::default() };
        assert_eq!(self_test(&cfg, &mut r, &mut chip, &own_arr), Err(outcome::BUSY));
    }

    /// A controller that fails with a given fault.
    struct Faulty(u32);
    impl Nand for Faulty {
        fn read_raw(&mut self, _: u32, _: &mut [u8; RAW]) -> bool {
            false
        }
        fn fault(&self) -> u32 {
            self.0
        }
    }

    #[test]
    fn the_ram_tests_proof_needs_hps_ivt_and_says_how_far_it_got() {
        let cfg = g2();
        let mut r = Reader::new(&cfg).unwrap();
        let d = mkdcd(&[(0xCC, 4, &[0x020C_4068, 1])]);
        let mut chip = Chip::default();
        put_image(&mut chip, cfg.fw[0].start, &hp_image(3 * 2048, &d, 5), &[]);
        assert_eq!(prove_on_hp(&cfg, &mut r, &mut chip), Ok(0));
        chip.pages.get_mut(&cfg.fw[0].start).unwrap()[1100] ^= 4;
        assert_eq!(prove_on_hp(&cfg, &mut r, &mut chip), Ok(0), "a corrected bit error still proves it");
        let mut chip = Chip::default();
        chip.pages.insert(cfg.fw[0].start, enc(&[0x5a; 2048]));
        assert_eq!(prove_on_hp(&cfg, &mut r, &mut chip), Err(outcome::MISMATCH), "decodes, no IVT");
        assert_eq!(prove_on_hp(&cfg, &mut r, &mut Chip::default()), Err(outcome::ERASED));
        let mut chip = Chip::default();
        chip.pages.insert(cfg.fw[0].start, vec![0u8; RAW]);
        assert_eq!(prove_on_hp(&cfg, &mut r, &mut chip), Err(outcome::MISMATCH), "all zeros is a codeword");
        chip.pages.insert(cfg.fw[0].start, (0..RAW).map(|i| (i * 37 + i / 7) as u8).collect());
        assert_eq!(prove_on_hp(&cfg, &mut r, &mut chip), Err(outcome::UNCORRECTABLE));
        for f in [outcome::BUSY, outcome::NOT_READY, outcome::NO_DATA, outcome::BUSY_AFTER] {
            assert_eq!(prove_on_hp(&cfg, &mut r, &mut Faulty(f)), Err(f));
            assert_eq!(self_test(&cfg, &mut r, &mut Faulty(f), &[0; 2048]), Err(f));
        }
    }

    /// A menu-shaped image: IVT at 0x400 for MENU_BASE, `dcd`, `pages` pages.
    fn menu_image(pages: u32, dcd: &[u8]) -> Vec<u8> {
        let mut img = hp_image(pages as usize * 2048, dcd, 7);
        let put = |p: &mut Vec<u8>, at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let base = MENU_BASE;
        put(&mut img, 0x404, base + 0x800);
        put(&mut img, 0x40c, if dcd.is_empty() { 0 } else { base + 0x440 });
        put(&mut img, 0x410, base + 0x420);
        put(&mut img, 0x414, base + 0x400);
        put(&mut img, 0x420, base);
        img
    }

    #[test]
    fn the_menu_image_is_loaded_from_the_loaders_block_and_checked() {
        use crate::config::MenuRef;
        let d = mkdcd(&[(0xCC, 4, &[0x020C_4068, 0xffff_ffff])]);
        let img = menu_image(6, &d);
        let hash = fnv1a(FNV_INIT, &img);
        let cfg = Config { menu: Some(MenuRef { page: 16, pages: 6, hash }), ..g2() };
        let mut chip = Chip::default();
        put_image(&mut chip, 2 * 64 + 16, &img, &[]);
        let mut r = Reader::new(&cfg).unwrap();
        let mut m = ram();
        assert_eq!(load_menu(&cfg, 2, &mut r, &mut chip, &mut m, 10), Ok(MENU_BASE + 0x800));
        assert_eq!(copied(&m, MENU_BASE, img.len()), img);
        assert_eq!(m.bus.writes, vec![(0x020C_4068, 4, 0xffff_ffff)], "its DCD ran");
        assert!(chip.reads.iter().all(|p| (2 * 64 + 16..2 * 64 + 22).contains(p)), "{:?}", chip.reads);
        let mut other = img.clone();
        other[5000] ^= 1;
        // Another image than the one named: refused (after its DCD and copy, before any jump).
        let mut chip = Chip::default();
        put_image(&mut chip, 2 * 64 + 16, &other, &[]);
        assert_eq!(load_menu(&cfg, 2, &mut r, &mut chip, &mut ram(), 10), Err(BootError::Menu));
        // Elsewhere than MENU_BASE, another size, no menu configured, nothing there.
        let mut moved = img.clone();
        for at in [0x404usize, 0x40c, 0x410, 0x414, 0x420] {
            let v = u32::from_le_bytes(moved[at..at + 4].try_into().unwrap()) - 0x1000;
            moved[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let mut chip = Chip::default();
        put_image(&mut chip, 16, &moved, &[]);
        let mut m = ram();
        assert_eq!(load_menu(&cfg, 0, &mut r, &mut chip, &mut m, 10), Err(BootError::Menu));
        assert!(m.bus.writes.is_empty() && m.mem.is_empty(), "refused before its DCD");
        let short = Config { menu: Some(MenuRef { page: 16, pages: 7, hash }), ..g2() };
        let mut chip = Chip::default();
        put_image(&mut chip, 16, &img, &[]);
        assert_eq!(load_menu(&short, 0, &mut r, &mut chip, &mut ram(), 10), Err(BootError::Menu));
        assert_eq!(load_menu(&g2(), 0, &mut r, &mut chip, &mut ram(), 10), Err(BootError::Menu));
        let mut empty = Chip::default();
        assert_eq!(load_menu(&cfg, 0, &mut r, &mut empty, &mut ram(), 10), Err(BootError::Image(ImageError::NoIvt)));
        assert_eq!(fnv1a(FNV_INIT, b"a"), 0xE40C_292C);
    }
}
