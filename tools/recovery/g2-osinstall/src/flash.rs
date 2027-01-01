//! What the Pr1sme install needs from a NAND: read raw pages of the window, erase a window block,
//! program a raw page of the window, ask Linux's bad-block table. The calculator's implementation
//! is [`crate::mtd`]; [`FakeFlash`] is a NAND in memory for the tests (sparse: the G2's chip is
//! 4096 blocks), with the faults a real one can have.

use std::collections::BTreeMap;

use prisme_g2_backup::nand::Geometry;

use crate::window::in_window;

/// A NAND the Pr1sme install can use.
pub trait BlockFlash {
    /// The geometry.
    fn geometry(&self) -> Geometry;
    /// Read one page raw (data then spare, as stored) into `out` (`raw_page()` bytes).
    /// `Err(errno)` when it could not be read.
    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32>;
    /// Erase `block` (only ever a window block). `Err(errno)` on failure.
    fn erase_block(&mut self, block: u32) -> Result<(), i32>;
    /// Program one raw page (data then spare, exactly as given; only ever a page of the window).
    fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32>;
    /// Linux's in-RAM bad-block table says `block` is bad.
    fn is_bad(&mut self, block: u32) -> Result<bool, i32>;
}

/// A NAND in memory, behaving like one: erasing sets a block to 0xFF, programming can only clear
/// bits. Like the Pr1sme install kit's kernel it refuses (`EROFS`) any erase or program outside the
/// window (blocks 12..4095) and any erase of a block its table calls bad (`EIO`), and records
/// the attempt, so a test can prove the tool never makes one.
#[derive(Debug, Clone)]
pub struct FakeFlash {
    pub geo: Geometry,
    /// Pages that are not erased (raw bytes); every other page reads all 0xFF.
    pub pages: BTreeMap<u32, Vec<u8>>,
    /// Linux's bad blocks.
    pub bad: Vec<u32>,
    /// An erase of this block fails (with EIO, the block half-erased), every time.
    pub erase_fails_block: Option<u32>,
    /// Programming this page fails with this errno (nothing written).
    pub program_fails: Option<(u32, i32)>,
    /// `(page, byte, bit)`: a weak cell that stays 1 when programmed to 0.
    pub stuck_bits: Vec<(u32, usize, u8)>,
    /// Pages whose raw read fails with this errno.
    pub unreadable: Vec<(u32, i32)>,
    /// Erases done (block numbers), refused ones included.
    pub erases: Vec<u32>,
    /// Pages programmed, refused ones included.
    pub programs: Vec<u32>,
    /// Pages read.
    pub reads: Vec<u32>,
    /// Erases or programs refused (outside the window, or a bad block).
    pub refused: u32,
}

impl FakeFlash {
    /// An erased chip of geometry `geo`.
    pub fn new(geo: Geometry) -> Self {
        FakeFlash {
            geo,
            pages: BTreeMap::new(),
            bad: vec![],
            erase_fails_block: None,
            program_fails: None,
            stuck_bits: vec![],
            unreadable: vec![],
            erases: vec![],
            programs: vec![],
            reads: vec![],
            refused: 0,
        }
    }

    /// A page's raw bytes as stored.
    pub fn page(&self, page: u32) -> Vec<u8> {
        self.pages.get(&page).cloned().unwrap_or_else(|| vec![0xFF; self.geo.raw_page()])
    }

    /// A block's raw bytes as stored.
    pub fn block(&self, block: u32) -> Vec<u8> {
        let ppb = self.geo.pages_per_block();
        (0..ppb).flat_map(|p| self.page(block * ppb + p)).collect()
    }

    /// Puts raw bytes (whole pages) at `block` without the window's rules (a test's set-up: HP's
    /// data, a bad block's marker).
    pub fn put_block(&mut self, block: u32, raw: &[u8]) {
        let rp = self.geo.raw_page();
        let ppb = self.geo.pages_per_block();
        for p in 0..ppb {
            let page = &raw[p as usize * rp..(p as usize + 1) * rp];
            if page.iter().all(|b| *b == 0xFF) {
                self.pages.remove(&(block * ppb + p));
            } else {
                self.pages.insert(block * ppb + p, page.to_vec());
            }
        }
    }
}

impl BlockFlash for FakeFlash {
    fn geometry(&self) -> Geometry {
        self.geo
    }

    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {
        self.reads.push(page);
        if page >= self.geo.blocks() * self.geo.pages_per_block() {
            return Err(libc::EINVAL);
        }
        if let Some(&(_, e)) = self.unreadable.iter().find(|(p, _)| *p == page) {
            return Err(e);
        }
        out.copy_from_slice(&self.page(page));
        Ok(())
    }

    fn erase_block(&mut self, block: u32) -> Result<(), i32> {
        self.erases.push(block);
        let ppb = self.geo.pages_per_block();
        if !in_window(&self.geo, block * ppb) {
            self.refused += 1;
            return Err(libc::EROFS);
        }
        if self.bad.contains(&block) {
            self.refused += 1;
            return Err(libc::EIO);
        }
        if self.erase_fails_block == Some(block) {
            self.pages.remove(&(block * ppb));
            return Err(libc::EIO);
        }
        for p in 0..ppb {
            self.pages.remove(&(block * ppb + p));
        }
        Ok(())
    }

    fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32> {
        self.programs.push(page);
        if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {
            self.refused += 1;
            return Err(libc::EROFS);
        }
        if let Some((p, e)) = self.program_fails {
            if p == page {
                return Err(e);
            }
        }
        let mut now = self.page(page);
        for (i, b) in raw.iter().enumerate() {
            now[i] &= *b;
        }
        for &(p, byte, bit) in &self.stuck_bits {
            if p == page {
                now[byte] |= 1 << bit;
            }
        }
        self.pages.insert(page, now);
        Ok(())
    }

    fn is_bad(&mut self, block: u32) -> Result<bool, i32> {
        Ok(self.bad.contains(&block))
    }
}
