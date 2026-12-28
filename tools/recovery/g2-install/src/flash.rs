//! What the installer needs from a NAND: read raw pages anywhere it may look (blocks 0..3),
//! erase a window block, program a raw page of the window. The calculator's implementation is
//! [`crate::mtd`]; [`FakeFlash`] is a NAND in memory for the tests, with the faults a real one
//! can have. (The same trait as the phase-3 restore's, with the window 0..3.)

use prisme_g2_backup::nand::Geometry;

use crate::window::in_window;

/// A NAND the installer can use.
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
}

/// A NAND in memory, behaving like one: erasing sets a block to 0xFF, programming can only
/// clear bits. Like the install kit's kernel it refuses (`EROFS`) any erase or program outside
/// the window (blocks 0..3), and records the attempt, so a test can prove the tool never makes
/// one.
#[derive(Debug, Clone)]
pub struct FakeFlash {
    /// Geometry.
    pub geo: Geometry,
    /// Raw contents: every raw page, in order.
    pub raw: Vec<u8>,
    /// The next erase fails with this errno (and leaves the block half-erased: its first page).
    pub erase_fails: Option<i32>,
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
    /// Erases or programs refused because they were outside the window.
    pub refused: u32,
}

impl FakeFlash {
    /// A fake holding `raw` (whole raw pages).
    pub fn new(geo: Geometry, raw: Vec<u8>) -> Self {
        assert_eq!(raw.len() % geo.raw_page(), 0);
        FakeFlash {
            geo,
            raw,
            erase_fails: None,
            erase_fails_block: None,
            program_fails: None,
            stuck_bits: vec![],
            unreadable: vec![],
            erases: vec![],
            programs: vec![],
            refused: 0,
        }
    }

    /// A page's raw bytes as stored.
    pub fn page(&self, page: u32) -> &[u8] {
        let p = self.geo.raw_page();
        &self.raw[page as usize * p..(page as usize + 1) * p]
    }

    /// A block's raw bytes as stored.
    pub fn block(&self, block: u32) -> &[u8] {
        let b = self.geo.raw_block();
        &self.raw[block as usize * b..(block as usize + 1) * b]
    }
}

impl BlockFlash for FakeFlash {
    fn geometry(&self) -> Geometry {
        self.geo
    }

    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {
        if let Some(&(_, e)) = self.unreadable.iter().find(|(p, _)| *p == page) {
            return Err(e);
        }
        out.copy_from_slice(self.page(page));
        Ok(())
    }

    fn erase_block(&mut self, block: u32) -> Result<(), i32> {
        self.erases.push(block);
        let ppb = self.geo.pages_per_block();
        if !in_window(&self.geo, block * ppb) {
            self.refused += 1;
            return Err(libc::EROFS);
        }
        let b = self.geo.raw_block();
        let start = block as usize * b;
        if self.erase_fails_block == Some(block) {
            self.raw[start..start + self.geo.raw_page()].fill(0xFF);
            return Err(libc::EIO);
        }
        if let Some(e) = self.erase_fails.take() {
            self.raw[start..start + self.geo.raw_page()].fill(0xFF);
            return Err(e);
        }
        self.raw[start..start + b].fill(0xFF);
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
        let rp = self.geo.raw_page();
        let start = page as usize * rp;
        for (i, b) in raw.iter().enumerate() {
            self.raw[start + i] &= *b;
        }
        for &(p, byte, bit) in &self.stuck_bits {
            if p == page {
                self.raw[start + byte] |= 1 << bit;
            }
        }
        Ok(())
    }
}
