//! A raw NAND image: every page's data then its spare area, as stored, in physical order
//! (the backup kit's `nand-raw.bin`, `tools/g2/backup`).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// Chip geometry of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chip {
    pub data: usize,
    pub spare: usize,
    pub pages_per_block: u32,
    pub blocks: u32,
}

impl Chip {
    /// Raw bytes per page.
    pub fn raw(&self) -> usize {
        self.data + self.spare
    }
    /// The G2's chip (Hynix H27U4G8F2DTR-BC): 2048 + 64, 64 pages per block.
    pub fn g2(blocks: u32) -> Chip {
        Chip { data: 2048, spare: 64, pages_per_block: 64, blocks }
    }
}

/// Read access to a raw image, page by page.
pub trait Flash {
    fn chip(&self) -> Chip;
    /// Reads raw page `page` (data then spare) into `buf` (`chip().raw()` bytes).
    fn read_page(&mut self, page: u32, buf: &mut [u8]) -> io::Result<()>;

    fn page(&mut self, page: u32) -> io::Result<Vec<u8>> {
        let mut b = vec![0u8; self.chip().raw()];
        self.read_page(page, &mut b)?;
        Ok(b)
    }
}

/// An image in memory (tests).
pub struct MemFlash {
    pub chip: Chip,
    pub bytes: Vec<u8>,
}

impl MemFlash {
    /// An erased chip.
    pub fn erased(chip: Chip) -> MemFlash {
        let len = chip.raw() * (chip.pages_per_block * chip.blocks) as usize;
        MemFlash { chip, bytes: vec![0xff; len] }
    }
    /// Replaces raw page `page`.
    pub fn put(&mut self, page: u32, raw: &[u8]) {
        let n = self.chip.raw();
        let at = page as usize * n;
        self.bytes[at..at + n].copy_from_slice(&raw[..n]);
    }
}

impl Flash for MemFlash {
    fn chip(&self) -> Chip {
        self.chip
    }
    fn read_page(&mut self, page: u32, buf: &mut [u8]) -> io::Result<()> {
        let n = self.chip.raw();
        let at = page as usize * n;
        let src = self
            .bytes
            .get(at..at + n)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "page past the end"))?;
        buf.copy_from_slice(src);
        Ok(())
    }
}

/// An image file, opened read-only.
pub struct FileFlash {
    chip: Chip,
    file: File,
    pos: u64,
}

impl FileFlash {
    /// Opens an image; its size must be a whole number of blocks of `chip`'s page and block
    /// size (the block count is taken from the size).
    pub fn open(path: &Path, mut chip: Chip) -> io::Result<FileFlash> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let block = (chip.raw() * chip.pages_per_block as usize) as u64;
        if len == 0 || len % block != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} bytes is not a whole number of {}-byte blocks ({} pages of {} + {} bytes)",
                    len, block, chip.pages_per_block, chip.data, chip.spare
                ),
            ));
        }
        chip.blocks = (len / block) as u32;
        Ok(FileFlash { chip, file, pos: 0 })
    }
}

impl Flash for FileFlash {
    fn chip(&self) -> Chip {
        self.chip
    }
    fn read_page(&mut self, page: u32, buf: &mut [u8]) -> io::Result<()> {
        let at = page as u64 * self.chip.raw() as u64;
        if at != self.pos {
            self.file.seek(SeekFrom::Start(at))?;
        }
        self.file.read_exact(buf)?;
        self.pos = at + buf.len() as u64;
        Ok(())
    }
}
