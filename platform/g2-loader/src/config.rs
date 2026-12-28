//! The loader's configuration block: what the installer read from HP's FCB, written into the
//! loader's image so that the loader never has to decode an FCB itself.
//!
//! 128 bytes at image offset [`OFFSET`] (`0x440`, right after the IVT at `0x400` and the boot
//! data at `0x420`), little-endian words. The installer (`tools/g2/install`) writes it with
//! [`Config::encode`]; the loader refuses to read NAND unless [`Config::decode`] accepts it
//! (magic, version, checksum, and a geometry the loader supports).
//!
//! | Word | Field |
//! |---|---|
//! | 0 | magic `"P1LD"` |
//! | 1 | version ([`VERSION`]) |
//! | 2, 3, 4 | page data bytes (2048), spare bytes (64), pages per block (64) |
//! | 5 | metadata bytes (the FCB's `MetadataBytes`) |
//! | 6, 7 | data bytes of ECC block 0 and of the further blocks (`EccBlock0Size`, `EccBlockNSize`) |
//! | 8 | BCH strength t of every block (`EccBlock0EccType`·2 = `EccBlockNEccType`·2) |
//! | 9 | further ECC blocks (`NumEccBlocksPerPage`) |
//! | 10 | bad-block-marker swap: byte in bits 0..15, bit in 16..18, bit 31 = on (`DISBBM` = 0) |
//! | 11, 12 | HP's firmware 1: first page, pages (the FCB's Firmware 1 before the install) |
//! | 13, 14 | HP's firmware 2: first page, pages |
//! | 15 | DBBT search area start page (`DBBTSearchAreaStartAddress`) |
//! | 16 | DBBT copies (bits 0..15) and stride in pages (bits 16..31) |
//! | 17 | how to start HP ([`HpStart`]) |
//! | 18 | the loader's own pages per copy (N; each copy at page `64·k + 1` of block k) |
//! | 19..30 | 0 |
//! | 31 | checksum: the one's complement of the byte sum of bytes 0..124 (as the FCB's) |

/// Offset of the block in the loader's image.
pub const OFFSET: usize = 0x440;
/// Its length.
pub const LEN: usize = 128;
/// `"P1LD"` as a little-endian word.
pub const MAGIC: u32 = u32::from_le_bytes(*b"P1LD");
/// Format version.
pub const VERSION: u32 = 1;

/// How the loader starts HP when no key asks for something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HpStart {
    /// The loader reads HP's image itself, as the ROM would (firmware 1, then 2); the ROM's
    /// secondary boot only if both fail. The default.
    Loader,
    /// Straight to the ROM's secondary boot (it boots Firmware 2 of the new FCB, HP's firmware
    /// 1, with its own NAND driver and DCD handling), after one warm reset.
    Rom,
}

/// One boot image of HP's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FwRef {
    pub start: u32,
    pub pages: u32,
}

/// The configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub page_data: u32,
    pub page_spare: u32,
    pub pages_per_block: u32,
    pub meta: u32,
    pub data0: u32,
    pub datan: u32,
    pub ecc_t: u32,
    pub nblocks: u32,
    /// Bad-block-marker swap: (payload byte, bit), or none.
    pub swap: Option<(u32, u32)>,
    /// HP's firmware 1 and 2, in the order the loader tries them.
    pub fw: [FwRef; 2],
    pub dbbt_start: u32,
    pub dbbt_copies: u32,
    pub dbbt_stride: u32,
    pub hp_start: HpStart,
    /// The loader's own pages per copy.
    pub own_pages: u32,
}

/// Why a block was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    Short,
    Magic,
    Version,
    Checksum,
    /// A geometry the loader does not support (or nonsense).
    Geometry,
    /// Firmware or DBBT pages outside the chip, or empty.
    Extent,
}

fn le32(b: &[u8], w: usize) -> u32 {
    u32::from_le_bytes([b[w * 4], b[w * 4 + 1], b[w * 4 + 2], b[w * 4 + 3]])
}

/// The checksum of a block (bytes 0..124).
pub fn checksum(b: &[u8]) -> u32 {
    !b[..LEN - 4].iter().fold(0u32, |s, x| s.wrapping_add(u32::from(*x)))
}

/// Pages on the G2's chip (4096 blocks of 64): the bound every page number is checked against.
pub const CHIP_PAGES: u32 = 4096 * 64;

impl Config {
    /// The 128 bytes.
    pub fn encode(&self) -> [u8; LEN] {
        let mut b = [0u8; LEN];
        let mut put = |w: usize, v: u32| b[w * 4..w * 4 + 4].copy_from_slice(&v.to_le_bytes());
        put(0, MAGIC);
        put(1, VERSION);
        put(2, self.page_data);
        put(3, self.page_spare);
        put(4, self.pages_per_block);
        put(5, self.meta);
        put(6, self.data0);
        put(7, self.datan);
        put(8, self.ecc_t);
        put(9, self.nblocks);
        put(10, self.swap.map_or(0, |(byte, bit)| (byte & 0xffff) | ((bit & 7) << 16) | (1 << 31)));
        put(11, self.fw[0].start);
        put(12, self.fw[0].pages);
        put(13, self.fw[1].start);
        put(14, self.fw[1].pages);
        put(15, self.dbbt_start);
        put(16, (self.dbbt_copies & 0xffff) | (self.dbbt_stride << 16));
        put(
            17,
            match self.hp_start {
                HpStart::Loader => 0,
                HpStart::Rom => 1,
            },
        );
        put(18, self.own_pages);
        let c = checksum(&b);
        b[LEN - 4..].copy_from_slice(&c.to_le_bytes());
        b
    }

    /// Reads and checks a block.
    pub fn decode(b: &[u8]) -> Result<Config, ConfigError> {
        if b.len() < LEN {
            return Err(ConfigError::Short);
        }
        if le32(b, 0) != MAGIC {
            return Err(ConfigError::Magic);
        }
        if le32(b, 1) != VERSION {
            return Err(ConfigError::Version);
        }
        if le32(b, 31) != checksum(b) {
            return Err(ConfigError::Checksum);
        }
        if (19..31).any(|w| le32(b, w) != 0) {
            return Err(ConfigError::Geometry);
        }
        let sw = le32(b, 10);
        let swap = if sw & (1 << 31) != 0 {
            if sw & 0x7ff8_0000 != 0 {
                return Err(ConfigError::Geometry);
            }
            Some((sw & 0xffff, (sw >> 16) & 7))
        } else if sw != 0 {
            return Err(ConfigError::Geometry);
        } else {
            None
        };
        let hp_start = match le32(b, 17) {
            0 => HpStart::Loader,
            1 => HpStart::Rom,
            _ => return Err(ConfigError::Geometry),
        };
        let d = le32(b, 16);
        let c = Config {
            page_data: le32(b, 2),
            page_spare: le32(b, 3),
            pages_per_block: le32(b, 4),
            meta: le32(b, 5),
            data0: le32(b, 6),
            datan: le32(b, 7),
            ecc_t: le32(b, 8),
            nblocks: le32(b, 9),
            swap,
            fw: [FwRef { start: le32(b, 11), pages: le32(b, 12) }, FwRef { start: le32(b, 13), pages: le32(b, 14) }],
            dbbt_start: le32(b, 15),
            dbbt_copies: d & 0xffff,
            dbbt_stride: d >> 16,
            hp_start,
            own_pages: le32(b, 18),
        };
        c.check()?;
        Ok(c)
    }

    /// The checks [`Config::decode`] applies (also run by the installer before writing).
    pub fn check(&self) -> Result<(), ConfigError> {
        use crate::page::{DATA, META_MAX, RAW, SPARE};
        let geometry_ok = self.page_data as usize == DATA
            && self.page_spare as usize == SPARE
            && self.pages_per_block == 64
            && self.meta as usize <= META_MAX
            && self.data0 == 512
            && self.datan == 512
            && (1..=crate::bch::T_MAX).contains(&self.ecc_t)
            && self.data0 + self.nblocks * self.datan == self.page_data
            && self.layout().bits() <= RAW * 8
            && match self.swap {
                Some((byte, _)) => (byte as usize) < DATA - 1,
                None => true,
            };
        if !geometry_ok {
            return Err(ConfigError::Geometry);
        }
        let in_chip = |start: u32, pages: u32| pages > 0 && start.checked_add(pages).is_some_and(|e| e <= CHIP_PAGES);
        if !self.fw.iter().all(|f| in_chip(f.start, f.pages))
            || !in_chip(self.dbbt_start, self.dbbt_copies.max(1) * self.dbbt_stride.max(1))
            || !(1..=8).contains(&self.dbbt_copies)
            || self.dbbt_stride == 0
            || !(1..=63).contains(&self.own_pages)
        {
            return Err(ConfigError::Extent);
        }
        Ok(())
    }

    /// The page layout of everything after the FCB.
    pub fn layout(&self) -> crate::page::Layout {
        crate::page::Layout {
            meta: self.meta as usize,
            data0: self.data0 as usize,
            datan: self.datan as usize,
            nblocks: self.nblocks as usize,
            t: self.ecc_t,
            swap: self.swap.map(|(b, s)| (b as usize, s)),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// HP's values on the owner's unit (HARDWARE.md, "NAND layout of the stock G2"): the
    /// documented FCB fields only.
    pub fn g2() -> Config {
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
            own_pages: 8,
        }
    }

    #[test]
    fn round_trip_and_refusals() {
        let c = g2();
        let b = c.encode();
        assert_eq!(Config::decode(&b), Ok(c));
        let mut x = b;
        x[0] ^= 1;
        assert_eq!(Config::decode(&x), Err(ConfigError::Magic));
        let mut x = b;
        x[44] ^= 1;
        assert_eq!(Config::decode(&x), Err(ConfigError::Checksum));
        assert_eq!(Config::decode(&b[..100]), Err(ConfigError::Short));
        for bad in [
            Config { ecc_t: 8, ..c },
            Config { meta: 100, ..c },
            Config { nblocks: 2, ..c },
            Config { page_data: 4096, ..c },
            Config { swap: Some((2047, 0)), ..c },
        ] {
            assert_eq!(Config::decode(&bad.encode()), Err(ConfigError::Geometry), "{bad:?}");
        }
        for bad in [
            Config { fw: [FwRef { start: 768, pages: 0 }, c.fw[1]], ..c },
            Config { fw: [c.fw[0], FwRef { start: CHIP_PAGES - 1, pages: 2 }], ..c },
            Config { own_pages: 0, ..c },
            Config { dbbt_copies: 0, ..c },
        ] {
            assert_eq!(Config::decode(&bad.encode()), Err(ConfigError::Extent), "{bad:?}");
        }
        let rom = Config { hp_start: HpStart::Rom, swap: None, ..c };
        assert_eq!(Config::decode(&rom.encode()), Ok(rom));
    }
}
