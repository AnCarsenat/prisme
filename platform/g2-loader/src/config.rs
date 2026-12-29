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
//! | 19 | `--menu-on-reset` ([`ResetRule`], phase 4b): 0 = off (the 4a behaviour); else bit 0 set, the register in bits 8..15 ([`ResetSource`]) |
//! | 20, 21 | the rule's mask and value (both 0 when off) |
//! | 22 | the boot menu's image (second stage, phase 4b): 0 = none (3 held gives the USB loading mode, as in 4a); else its first page inside the loader's block in bits 0..7 and its pages in bits 16..23 ([`MenuRef`]) |
//! | 23 | the menu image's FNV-1a hash ([`crate::boot::fnv1a`], over its `pages` · 2048 bytes) |
//! | 24 | 1 = a RAM test (`tools/g2/install/try-loader.sh`: the image came over USB, the NAND holds HP's own layout, the menu image is already in DRAM); 0 in every installed image |
//! | 25..29 | with the marker swap on (word 10 bit 31): the two image bytes at the swap's payload byte of each of the image's first 9 pages, page 0 first (byte `2048·k + byte` in the low byte of each pair, then `+ 1`), 2 bytes unused; else 0. The first stage's `_start` writes them back over what the ROM loaded ([`swap_fix`], install-design §9.8) |
//! | 30 | [`SWAP_FIX_TAG`] when words 25..29 hold them, else 0 (and words 25..29 0) |
//! | 31 | checksum: the one's complement of the byte sum of bytes 0..124 (as the FCB's) |

/// Offset of the block in the loader's image.
pub const OFFSET: usize = 0x440;
/// Its length.
pub const LEN: usize = 128;
/// `"P1LD"` as a little-endian word.
pub const MAGIC: u32 = u32::from_le_bytes(*b"P1LD");
/// Format version. 2: words 25..29 hold the swap-position bytes ([`swap_fix`]).
pub const VERSION: u32 = 2;
/// The first word of the swap-position bytes, and the pages they cover (the first stage's 9).
pub const SWAP_FIX_WORD: usize = 25;
pub const SWAP_FIX_PAGES: usize = 9;
/// Word 30 when words 25..29 hold the swap-position bytes: `"SWFX"`.
pub const SWAP_FIX_TAG: u32 = u32::from_le_bytes(*b"SWFX");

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

/// The register the `--menu-on-reset` rule reads (read only; never written by the loader).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetSource {
    /// `SRC_SRSR` (`0x020D8008`), the reset controller's sticky reset status.
    SrcSrsr = 1,
    /// `SNVS_HPSR` (`0x020CC014`), the SNVS high-power status (the On button's state, ...).
    SnvsHpsr = 2,
    /// `SNVS_LPSR` (`0x020CC04C`), the SNVS low-power status (latched events).
    SnvsLpsr = 3,
}

impl ResetSource {
    /// The register's address.
    pub fn addr(self) -> u32 {
        match self {
            ResetSource::SrcSrsr => 0x020D_8008,
            ResetSource::SnvsHpsr => 0x020C_C014,
            ResetSource::SnvsLpsr => 0x020C_C04C,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ResetSource::SrcSrsr => "srsr",
            ResetSource::SnvsHpsr => "hpsr",
            ResetSource::SnvsLpsr => "lpsr",
        }
    }
    fn from(v: u32) -> Option<ResetSource> {
        match v {
            1 => Some(ResetSource::SrcSrsr),
            2 => Some(ResetSource::SnvsHpsr),
            3 => Some(ResetSource::SnvsLpsr),
            _ => None,
        }
    }
}

/// `--menu-on-reset`: how the loader tells a press of RESET from a power-up by On, so that a
/// plain RESET opens the menu (install-design §8.2). **Off unless the installer is given a rule**,
/// which needs the hardware fact H2 (the owner's `tools/g2/facts` readings of `SRC_SRSR`,
/// `SNVS_HPSR` and `SNVS_LPSR` after On, after RESET and after a watchdog restart): RESET was
/// pressed when `(register & mask) == value`. The loader only reads the register; it applies
/// the rule only when no key is held and no "HP once" marker is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResetRule {
    pub source: ResetSource,
    pub mask: u32,
    pub value: u32,
}

impl ResetRule {
    /// Whether a register reading says "RESET was pressed".
    pub fn matches(&self, reading: u32) -> bool {
        reading & self.mask == self.value
    }

    /// Parses `REG:MASK:VALUE` (REG `srsr`, `hpsr` or `lpsr`; MASK and VALUE in hex, `0x`
    /// optional; MASK not zero, VALUE inside MASK).
    pub fn parse(s: &str) -> Option<ResetRule> {
        let mut it = s.split(':');
        let source = match it.next()? {
            "srsr" => ResetSource::SrcSrsr,
            "hpsr" => ResetSource::SnvsHpsr,
            "lpsr" => ResetSource::SnvsLpsr,
            _ => return None,
        };
        let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16).ok();
        let mask = hex(it.next()?)?;
        let value = hex(it.next()?)?;
        if it.next().is_some() {
            return None;
        }
        let r = ResetRule { source, mask, value };
        r.valid().then_some(r)
    }

    fn valid(&self) -> bool {
        self.mask != 0 && self.value & !self.mask == 0
    }
}

/// One boot image of HP's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FwRef {
    pub start: u32,
    pub pages: u32,
}

/// The boot menu's image (the second stage, phase 4b): pages `page .. page + pages` of the block
/// the loader was found in (each of blocks 0..3 holds a copy), an i.MX boot image (IVT, boot data,
/// Pr1sme's DRAM set-up as its DCD) that runs in DRAM. Kept out of the first stage so that the image
/// the ROM loads stays the size of 4a's (install-design §9, the 4b incident).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuRef {
    /// First page inside the block.
    pub page: u32,
    pub pages: u32,
    /// [`crate::boot::fnv1a`] of its `pages` · 2048 bytes.
    pub hash: u32,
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
    /// `--menu-on-reset` (phase 4b): `None`, the default, keeps a plain RESET on the 4a path.
    pub menu_on_reset: Option<ResetRule>,
    /// The boot menu's image, if installed.
    pub menu: Option<MenuRef>,
    /// A RAM test (word 24): never in an installed image.
    pub ram_test: bool,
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

// Not inlined: one call per word instead of four byte loads each (the first stage's 9 pages).
#[inline(never)]
fn le32(b: &[u8], w: usize) -> u32 {
    u32::from_le_bytes([b[w * 4], b[w * 4 + 1], b[w * 4 + 2], b[w * 4 + 3]])
}

/// The checksum of a block (bytes 0..124).
pub fn checksum(b: &[u8]) -> u32 {
    !b[..LEN - 4].iter().fold(0u32, |s, x| s.wrapping_add(u32::from(*x)))
}

/// The marker swap (install-design §9.8): with `DISBBM` = 0 the installer writes each page with
/// the payload bits at the swap position exchanged with metadata byte 0, as Linux's `gpmi-nand`
/// does, so that the spare area's first byte keeps the factory marker's place (0xFF). Whether the
/// ROM swaps them back when it loads the first stage is not documented; if it does not, the two
/// payload bytes at the swap position of every page are wrong in memory (HP's own pages hold 0xFF
/// at both places, so they read the same either way). The installer therefore records the image's
/// two bytes at that position of each of the first [`SWAP_FIX_PAGES`] pages in words 25..29 of the
/// configuration block (in page 0, before the first swap position), and the first stage's
/// `_start` writes them back before anything else runs: right whatever the ROM did. Writes them
/// into `image` (the whole first-stage image, the configuration block encoded at [`OFFSET`]) and
/// tags them (word 30, [`SWAP_FIX_TAG`]: the first stage writes nothing back without it) and
/// recomputes the checksum; nothing with the swap off.
pub fn swap_fix(image: &mut [u8]) {
    let cb = OFFSET;
    let w10 = le32(&image[cb..cb + LEN], 10);
    if w10 >> 31 == 0 {
        return;
    }
    let byte = (w10 & 0xffff) as usize;
    for k in 0..SWAP_FIX_PAGES {
        for j in 0..2 {
            let v = image.get(k * crate::page::DATA + byte + j).copied().unwrap_or(0);
            image[cb + SWAP_FIX_WORD * 4 + 2 * k + j] = v;
        }
    }
    image[cb + 30 * 4..cb + 31 * 4].copy_from_slice(&SWAP_FIX_TAG.to_le_bytes());
    let c = checksum(&image[cb..cb + LEN]);
    image[cb + LEN - 4..cb + LEN].copy_from_slice(&c.to_le_bytes());
}

/// What the first stage's `p1ld_swap_fix` does (main.rs, in assembly), for the installer's check
/// and the tests: on `mem`, the image as loaded (from its start, 0x00907000): with the tag, the recorded
/// bytes written back at the swap position of each page.
pub fn start_write_back(mem: &mut [u8]) {
    if mem.len() < OFFSET + LEN || le32(&mem[OFFSET..], 30) != SWAP_FIX_TAG {
        return;
    }
    let byte = (le32(&mem[OFFSET..], 10) & 0xffff) as usize;
    for k in 0..SWAP_FIX_PAGES {
        for j in 0..2 {
            let v = mem[OFFSET + SWAP_FIX_WORD * 4 + 2 * k + j];
            if let Some(m) = mem.get_mut(k * crate::page::DATA + byte + j) {
                *m = v;
            }
        }
    }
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
        if let Some(r) = self.menu_on_reset {
            put(19, 1 | ((r.source as u32) << 8));
            put(20, r.mask);
            put(21, r.value);
        }
        if let Some(m) = self.menu {
            put(22, (m.page & 0xff) | ((m.pages & 0xff) << 16));
            put(23, m.hash);
        }
        put(24, u32::from(self.ram_test));
        let c = checksum(&b);
        b[LEN - 4..].copy_from_slice(&c.to_le_bytes());
        b
    }

    /// Reads and checks a block.
    pub fn decode(b: &[u8]) -> Result<Config, ConfigError> {
        // A fixed-size view: no bounds check per word.
        let b: &[u8; LEN] = match b.get(..LEN).and_then(|x| x.try_into().ok()) {
            Some(x) => x,
            None => return Err(ConfigError::Short),
        };
        if le32(b, 0) != MAGIC {
            return Err(ConfigError::Magic);
        }
        if le32(b, 1) != VERSION {
            return Err(ConfigError::Version);
        }
        if le32(b, 31) != checksum(b) {
            return Err(ConfigError::Checksum);
        }
        // Words 25..29: the swap-position bytes (any value) under the tag, with the swap on; else 0.
        match le32(b, 30) {
            SWAP_FIX_TAG if le32(b, 10) >> 31 == 1 => {}
            0 if (25..30).all(|w| le32(b, w) == 0) => {}
            _ => return Err(ConfigError::Geometry),
        }
        let menu_on_reset = match le32(b, 19) {
            0 if le32(b, 20) == 0 && le32(b, 21) == 0 => None,
            w if w & !0xff01 == 0 && w & 1 == 1 => {
                let r = ResetRule {
                    source: ResetSource::from((w >> 8) & 0xff).ok_or(ConfigError::Geometry)?,
                    mask: le32(b, 20),
                    value: le32(b, 21),
                };
                if !r.valid() {
                    return Err(ConfigError::Geometry);
                }
                Some(r)
            }
            _ => return Err(ConfigError::Geometry),
        };
        let mw = le32(b, 22);
        let menu = match mw {
            0 if le32(b, 23) == 0 => None,
            w if w != 0 && w & !0x00ff_00ff == 0 => Some(MenuRef { page: w & 0xff, pages: w >> 16, hash: le32(b, 23) }),
            _ => return Err(ConfigError::Geometry),
        };
        let ram_test = match le32(b, 24) {
            0 => false,
            1 => true,
            _ => return Err(ConfigError::Geometry),
        };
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
            menu_on_reset,
            menu,
            ram_test,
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
            && self.ecc_t.wrapping_sub(1) < crate::bch::T_MAX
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
            || self.dbbt_copies.wrapping_sub(1) >= 8
            || self.dbbt_stride == 0
            || self.own_pages.wrapping_sub(1) >= 63
            || self
                .menu
                .is_some_and(|m| m.pages == 0 || m.page < 1 + self.own_pages || m.page + m.pages > self.pages_per_block)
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
            menu_on_reset: None,
            menu: None,
            ram_test: false,
        }
    }

    /// The values `p1ld_swap_fix` (firmware main.rs, assembly) hard-codes.
    #[test]
    fn the_start_up_hard_codes_the_configurations_constants() {
        assert_eq!(0x0090_7000 + OFFSET, 0x0090_7440);
        assert_eq!(SWAP_FIX_TAG, 0x5846_5753);
        assert_eq!((SWAP_FIX_WORD * 4, 30 * 4, 10 * 4), (100, 120, 40));
        assert_eq!(SWAP_FIX_PAGES, 9);
        const { assert!(SWAP_FIX_WORD * 4 + 2 * SWAP_FIX_PAGES <= 30 * 4) };
    }

    /// install-design §9.8: whatever the ROM does at the swap position (swaps back, does not
    /// swap: the spare area's 0xFF, or swaps whole bytes), the image is right after `_start`.
    #[test]
    fn the_swap_position_is_right_whatever_the_rom_did() {
        let mut image: Vec<u8> = (0..18432u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        image[OFFSET..OFFSET + LEN].copy_from_slice(&g2().encode());
        swap_fix(&mut image);
        assert_eq!(Config::decode(&image[OFFSET..OFFSET + LEN]).map(|c| c.swap), Ok(Some((1992, 4))));
        assert_eq!(&image[OFFSET + 100..OFFSET + 102], &image[1992..1994]);
        assert_eq!(&image[OFFSET + 116..OFFSET + 118], &image[8 * 2048 + 1992..8 * 2048 + 1994]);
        let roms: [fn(&mut [u8], usize); 3] = [
            |_m, _k| {},
            // No swap: the payload bits 1992:4..1993:3 are the spare area's first byte, 0xFF.
            |m, k| {
                m[k * 2048 + 1992] |= 0xf0;
                m[k * 2048 + 1993] |= 0x0f;
            },
            // A byte-wise swap: byte 1992 is metadata byte 0.
            |m, k| m[k * 2048 + 1992] = 0x5a,
        ];
        for rom in roms {
            let mut mem = image.clone();
            for k in 0..SWAP_FIX_PAGES {
                rom(&mut mem, k);
            }
            start_write_back(&mut mem);
            assert_eq!(mem, image);
        }
        // Without the tag nothing is written back; with the swap off nothing is recorded.
        let mut untagged = image.clone();
        untagged[OFFSET + 120..OFFSET + 124].fill(0);
        let mut mem = untagged.clone();
        mem[1992] = 0;
        start_write_back(&mut mem);
        assert_eq!(mem[1992], 0);
        assert_eq!(Config::decode(&untagged[OFFSET..OFFSET + LEN]), Err(ConfigError::Checksum));
        let mut off = image.clone();
        off[OFFSET..OFFSET + LEN].copy_from_slice(&Config { swap: None, ..g2() }.encode());
        let before = off.clone();
        swap_fix(&mut off);
        assert_eq!(off, before);
        // The tag with the swap off, or bytes without the tag: refused.
        let mut b = Config { swap: None, ..g2() }.encode();
        b[120..124].copy_from_slice(&SWAP_FIX_TAG.to_le_bytes());
        let c = checksum(&b);
        b[124..].copy_from_slice(&c.to_le_bytes());
        assert_eq!(Config::decode(&b), Err(ConfigError::Geometry));
        let mut b = g2().encode();
        b[100] = 1;
        let c = checksum(&b);
        b[124..].copy_from_slice(&c.to_le_bytes());
        assert_eq!(Config::decode(&b), Err(ConfigError::Geometry));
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

    #[test]
    fn menu_on_reset() {
        let c = g2();
        // Off: words 19..21 zero, the 4a block byte for byte.
        let b = c.encode();
        assert!(b[19 * 4..22 * 4].iter().all(|x| *x == 0));
        let r = ResetRule::parse("srsr:0x8:8").unwrap();
        assert_eq!(r, ResetRule { source: ResetSource::SrcSrsr, mask: 8, value: 8 });
        let on = Config { menu_on_reset: Some(r), ..c };
        assert_eq!(Config::decode(&on.encode()), Ok(on));
        assert!(r.matches(0x9) && !r.matches(0x1));
        let l = ResetRule::parse("lpsr:40000:0").unwrap();
        assert!(l.matches(0) && !l.matches(0x40000));
        for bad in ["srsr:0:0", "srsr:1:2", "pmic:1:1", "srsr:1", "srsr:1:1:1", "srsr:x:1"] {
            assert_eq!(ResetRule::parse(bad), None, "{bad}");
        }
        // A block with a bad rule is refused as a whole.
        let mut x = on.encode();
        x[19 * 4 + 1] = 9; // no such register
        let k = checksum(&x);
        x[124..].copy_from_slice(&k.to_le_bytes());
        assert_eq!(Config::decode(&x), Err(ConfigError::Geometry));
        let mut x = c.encode();
        x[20 * 4] = 1; // a mask without the rule
        let k = checksum(&x);
        x[124..].copy_from_slice(&k.to_le_bytes());
        assert_eq!(Config::decode(&x), Err(ConfigError::Geometry));
        assert_eq!(ResetSource::SrcSrsr.addr(), 0x020D_8008);
    }

    #[test]
    fn menu_image_and_ram_test() {
        let c = g2();
        // Neither: words 22..24 zero, the 4a block byte for byte.
        assert!(c.encode()[22 * 4..25 * 4].iter().all(|x| *x == 0));
        let m = MenuRef { page: 16, pages: 12, hash: 0x1234_5678 };
        let on = Config { menu: Some(m), ..c };
        let b = on.encode();
        assert_eq!(&b[22 * 4..24 * 4], &[16, 0, 12, 0, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(Config::decode(&b), Ok(on));
        let t = Config { ram_test: true, ..on };
        assert_eq!(Config::decode(&t.encode()), Ok(t));
        // The menu inside the block, after the loader's own pages.
        for bad in [
            MenuRef { page: 8, pages: 4, hash: 0 },  // over the loader (own_pages 8)
            MenuRef { page: 16, pages: 0, hash: 0 }, // empty
            MenuRef { page: 60, pages: 8, hash: 0 }, // past the block
        ] {
            assert_eq!(Config::decode(&Config { menu: Some(bad), ..c }.encode()), Err(ConfigError::Extent), "{bad:?}");
        }
        let fix = |mut x: [u8; LEN]| {
            let k = checksum(&x);
            x[124..].copy_from_slice(&k.to_le_bytes());
            Config::decode(&x)
        };
        let mut x = c.encode();
        x[24 * 4] = 2; // not a flag
        assert_eq!(fix(x), Err(ConfigError::Geometry));
        let mut x = c.encode();
        x[23 * 4] = 1; // a hash without a menu
        assert_eq!(fix(x), Err(ConfigError::Geometry));
        let mut x = on.encode();
        x[22 * 4 + 3] = 1; // bits outside the fields
        assert_eq!(fix(x), Err(ConfigError::Geometry));
        let mut x = c.encode();
        x[25 * 4] = 1; // a reserved word
        assert_eq!(fix(x), Err(ConfigError::Geometry));
    }
}
