//! What the reader needs from a NAND: its geometry and three ways to read it. Nothing here can
//! write: the trait has no such method, and the calculator's implementation ([`crate::mtd`])
//! opens the device read-only and refuses a writeable one.

use crate::proto::EccPage;

/// The HP Prime G2's NAND (docs/HARDWARE.md §1): 512 MiB, 128 KiB blocks, 2048 + 64-byte pages.
pub const G2: Geometry = Geometry { size: 512 << 20, erasesize: 128 << 10, writesize: 2048, oobsize: 64 };

/// A NAND's geometry, as MTD reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    /// Bytes of data (spare areas not counted).
    pub size: u64,
    /// Block (erase unit) size, data only.
    pub erasesize: u32,
    /// Page data area.
    pub writesize: u32,
    /// Page spare area (OOB).
    pub oobsize: u32,
}

impl Geometry {
    /// Pages in a block.
    pub fn pages_per_block(&self) -> u32 {
        self.erasesize / self.writesize.max(1)
    }
    /// Blocks in the chip.
    pub fn blocks(&self) -> u32 {
        (self.size / u64::from(self.erasesize.max(1))) as u32
    }
    /// A raw page: data then spare.
    pub fn raw_page(&self) -> usize {
        (self.writesize + self.oobsize) as usize
    }
    /// A raw block: every raw page.
    pub fn raw_block(&self) -> usize {
        self.raw_page() * self.pages_per_block() as usize
    }
    /// Sane for this protocol: whole pages and blocks, a block that fits one frame.
    pub fn is_sane(&self) -> bool {
        self.writesize >= 512
            && self.erasesize >= self.writesize
            && self.erasesize % self.writesize == 0
            && self.size % u64::from(self.erasesize) == 0
            && self.size > 0
            && self.raw_block() + 64 * 16 <= crate::proto::MAX_PAYLOAD
    }
}

/// A readable NAND.
pub trait Nand {
    /// The geometry.
    fn geometry(&self) -> Geometry;
    /// Is the block marked bad in Linux's (in-RAM) bad-block table? `Err(errno)`: unknown.
    fn is_bad(&mut self, block: u32) -> Result<bool, i32>;
    /// Read one page raw (no ECC) into `out` (`raw_page()` bytes: data then spare).
    /// `Err(errno)` when it could not be read (then `out` is zeroed).
    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32>;
    /// Read one page's data area through ECC into `out` (`writesize` bytes).
    fn read_ecc(&mut self, page: u32, out: &mut [u8]) -> EccPage;
}

/// A NAND in memory, for tests: fixed contents, some bad blocks, pages that cannot be read,
/// and bits that flip on some reads (as weak NAND cells do in raw reads).
#[derive(Debug, Clone)]
pub struct FakeNand {
    /// Geometry.
    pub geo: Geometry,
    /// Raw contents: every raw page, in order.
    pub raw: Vec<u8>,
    /// Bad blocks.
    pub bad: Vec<u32>,
    /// Pages whose raw read fails with this errno.
    pub unreadable: Vec<(u32, i32)>,
    /// `(page, byte, bit, reads)`: that bit reads inverted on the listed read numbers of the
    /// page (1 = the first read).
    pub flips: Vec<(u32, usize, u8, Vec<u32>)>,
    /// Reads so far, per page.
    pub reads: std::collections::HashMap<u32, u32>,
}

impl FakeNand {
    /// A fake with contents derived from `seed`.
    pub fn new(geo: Geometry, seed: u32) -> Self {
        let n = geo.raw_block() * geo.blocks() as usize;
        let mut raw = vec![0u8; n];
        let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
        for b in raw.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *b = x as u8;
        }
        FakeNand { geo, raw, bad: vec![], unreadable: vec![], flips: vec![], reads: Default::default() }
    }

    /// A page's raw bytes as stored.
    pub fn page(&self, page: u32) -> &[u8] {
        let p = self.geo.raw_page();
        &self.raw[page as usize * p..(page as usize + 1) * p]
    }
}

impl Nand for FakeNand {
    fn geometry(&self) -> Geometry {
        self.geo
    }
    fn is_bad(&mut self, block: u32) -> Result<bool, i32> {
        Ok(self.bad.contains(&block))
    }
    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {
        let n = {
            let r = self.reads.entry(page).or_insert(0);
            *r += 1;
            *r
        };
        if let Some(&(_, e)) = self.unreadable.iter().find(|(p, _)| *p == page) {
            out.fill(0);
            return Err(e);
        }
        out.copy_from_slice(self.page(page));
        for (p, byte, bit, reads) in &self.flips {
            if *p == page && reads.contains(&n) {
                out[*byte] ^= 1 << bit;
            }
        }
        Ok(())
    }
    fn read_ecc(&mut self, page: u32, out: &mut [u8]) -> EccPage {
        let ws = self.geo.writesize as usize;
        out.copy_from_slice(&self.page(page)[..ws]);
        // Pretend: page 1 of every block had two bit flips corrected.
        if page % self.geo.pages_per_block() == 1 {
            EccPage { status: 117, corrected: 2, uncorrectable: 0, max_bitflips: 2 }
        } else {
            EccPage::default()
        }
    }
}
