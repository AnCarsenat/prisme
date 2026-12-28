//! The boot ROM's documented NAND structures, as field values.
//!
//! - **FCB** (Firmware Configuration Block), 1024 bytes: i.MX6ULL reference manual, "System
//!   Boot", NAND boot; field order from U-Boot `arch/arm/include/asm/mach-imx/imx-nandbcb.h`
//!   (`struct fcb_block`, from barebox and NXP imx-kobs).
//! - **DBBT** (Discovered Bad Block Table): same sources (`struct dbbt_block`,
//!   `fill_dbbt_data` in `cmd_nandbcb.c`).
//! - **IVT**, **boot data** and the **DCD header** of a boot image: reference manual, "Program
//!   image"; U-Boot `include/imximage.h`.
//!
//! Only these header fields are read. What a boot image contains beyond them is not looked
//! at (ADR-0003).

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// `"FCB "` read as a little-endian word.
pub const FCB_FINGERPRINT: u32 = 0x2042_4346;
/// `"DBBT"` read as a little-endian word.
pub const DBBT_FINGERPRINT: u32 = 0x5442_4244;
/// Offset of a boot image's IVT in its first page on NAND (`FLASH_OFFSET_STANDARD`).
pub const IVT_OFFSET_NAND: usize = 0x400;

/// The FCB's fields (names after `struct fcb_block`; the reference manual's names in the docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fcb {
    pub checksum: u32,
    pub fingerprint: u32,
    pub version: u32,
    /// data setup, data hold, address setup, data sample time (ROM timing, in GPMI cycles)
    pub timing: [u8; 4],
    /// NAND timing, tREA, tRLOH, tRHOH (for applications, not the ROM)
    pub app_timing: [u8; 4],
    pub page_size: u32,
    pub total_page_size: u32,
    pub sectors_per_block: u32,
    pub nr_nand: u32,
    pub nr_die: u32,
    pub cell_type: u32,
    /// `EccBlockNEccType`: further blocks' BCH level, in the engine's encoding (t / 2).
    pub ecc_block_n_type: u32,
    /// `EccBlock0Size`
    pub ecc_block0_size: u32,
    /// `EccBlockNSize`
    pub ecc_block_n_size: u32,
    /// `EccBlock0EccType`: block 0's BCH level, t / 2.
    pub ecc_block0_type: u32,
    /// `MetadataBytes`
    pub metadata_bytes: u32,
    /// `NumEccBlocksPerPage`: further blocks after block 0.
    pub num_ecc_blocks: u32,
    /// The SDK copies of the ECC fields (ignored by the ROM).
    pub sdk: [u32; 6],
    /// `EraseThreshold`
    pub erase_threshold: u32,
    pub boot_patch: u32,
    pub patch_sectors: u32,
    pub firmware1_starting_page: u32,
    pub firmware2_starting_page: u32,
    pub pages_in_firmware1: u32,
    pub pages_in_firmware2: u32,
    pub dbbt_search_area_start: u32,
    pub bad_block_marker_byte: u32,
    pub bad_block_marker_start_bit: u32,
    pub bb_marker_physical_offset: u32,
    /// `BCH_Type`: 0 = GF(2^13), 1 = GF(2^14)
    pub bch_type: u32,
    /// TM timing fields: read latency, preamble delay, CE delay, postamble delay, command
    /// address pause, data pause, speed, busy timeout
    pub tm: [u32; 8],
    /// `DISBBM`: 1 = bad-block-marker swap disabled
    pub disbbm: u32,
    /// `BBMarkerPhysicalOffsetInSpareData`
    pub bbm_spare_offset: u32,
    pub onfi_sync_enable: u32,
    pub onfi_sync_speed: u32,
    pub onfi_sync_nand_data: u32,
    pub disbbm_search: u32,
    pub disbbm_search_limit: u32,
    pub read_retry_enable: u32,
    /// Words after the named fields that are not zero (offset, value), reported as such.
    pub nonzero_reserved: Vec<(usize, u32)>,
}

impl Fcb {
    /// Parses the FCB's 1024 bytes (the decoded payload of an FCB page).
    pub fn parse(b: &[u8]) -> Option<Fcb> {
        if b.len() < 1024 {
            return None;
        }
        let w = |i: usize| le32(b, i * 4);
        let fcb = Fcb {
            checksum: w(0),
            fingerprint: w(1),
            version: w(2),
            timing: [b[12], b[13], b[14], b[15]],
            app_timing: [b[16], b[17], b[18], b[19]],
            page_size: w(5),
            total_page_size: w(6),
            sectors_per_block: w(7),
            nr_nand: w(8),
            nr_die: w(9),
            cell_type: w(10),
            ecc_block_n_type: w(11),
            ecc_block0_size: w(12),
            ecc_block_n_size: w(13),
            ecc_block0_type: w(14),
            metadata_bytes: w(15),
            num_ecc_blocks: w(16),
            sdk: [w(17), w(18), w(19), w(20), w(21), w(22)],
            erase_threshold: w(23),
            boot_patch: w(24),
            patch_sectors: w(25),
            firmware1_starting_page: w(26),
            firmware2_starting_page: w(27),
            pages_in_firmware1: w(28),
            pages_in_firmware2: w(29),
            dbbt_search_area_start: w(30),
            bad_block_marker_byte: w(31),
            bad_block_marker_start_bit: w(32),
            bb_marker_physical_offset: w(33),
            bch_type: w(34),
            tm: [w(35), w(36), w(37), w(38), w(39), w(40), w(41), w(42)],
            disbbm: w(43),
            bbm_spare_offset: w(44),
            onfi_sync_enable: w(45),
            onfi_sync_speed: w(46),
            onfi_sync_nand_data: w(47),
            // w(48..54) reserved2[6]
            disbbm_search: w(54),
            disbbm_search_limit: w(55),
            // w(56..71) reserved3[15]
            read_retry_enable: w(71),
            nonzero_reserved: (48..54)
                .chain(56..71)
                .chain(72..256)
                .filter(|i| w(*i) != 0)
                .map(|i| (i * 4, w(i)))
                .collect(),
        };
        if fcb.fingerprint != FCB_FINGERPRINT {
            return None;
        }
        Some(fcb)
    }

    /// The checksum the FCB should carry: the one's complement of the byte sum of bytes
    /// 4..1024 (U-Boot `calc_chksum`).
    pub fn expected_checksum(b: &[u8]) -> u32 {
        !b[4..1024].iter().fold(0u32, |s, x| s.wrapping_add(u32::from(*x)))
    }

    /// The BCH layout the ROM reads the boot images (and the DBBT) with.
    pub fn geometry(&self) -> crate::geometry::Geometry {
        crate::geometry::Geometry {
            meta: self.metadata_bytes as usize,
            data0: self.ecc_block0_size as usize,
            datan: self.ecc_block_n_size as usize,
            ecc0: self.ecc_block0_type * 2,
            eccn: self.ecc_block_n_type * 2,
            nblocks: self.num_ecc_blocks as usize,
            gf: if self.bch_type == 1 { 14 } else { 13 },
            bbm_swap: if self.disbbm == 0 {
                Some((self.bad_block_marker_byte as usize, self.bad_block_marker_start_bit))
            } else {
                None
            },
        }
    }
}

/// The DBBT header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dbbt {
    pub checksum: u32,
    pub fingerprint: u32,
    pub version: u32,
    pub number_bb: u32,
    /// `DBBTNumOfPages`: pages of bad-block data that follow (0 = no bad block listed)
    pub dbbt_pages: u32,
}

impl Dbbt {
    pub fn parse(b: &[u8]) -> Option<Dbbt> {
        if b.len() < 20 || le32(b, 4) != DBBT_FINGERPRINT {
            return None;
        }
        Some(Dbbt {
            checksum: le32(b, 0),
            fingerprint: le32(b, 4),
            version: le32(b, 8),
            number_bb: le32(b, 12),
            dbbt_pages: le32(b, 16),
        })
    }

    /// The bad-block data page (4 pages after the header in the search area): a count at
    /// byte 4, then the block numbers (U-Boot `fill_dbbt_data`). `None` if the count does not
    /// fit the page.
    pub fn parse_list(b: &[u8]) -> Option<Vec<u32>> {
        if b.len() < 8 {
            return None;
        }
        let n = le32(b, 4) as usize;
        if 8 + n * 4 > b.len() {
            return None;
        }
        Some((0..n).map(|i| le32(b, 8 + i * 4)).collect())
    }
}

/// An IVT (v2, HAB4) header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ivt {
    pub tag: u8,
    pub length: u16,
    pub version: u8,
    pub entry: u32,
    pub reserved1: u32,
    pub dcd: u32,
    pub boot_data: u32,
    pub self_addr: u32,
    pub csf: u32,
    pub reserved2: u32,
}

impl Ivt {
    pub fn parse(b: &[u8]) -> Option<Ivt> {
        if b.len() < 32 {
            return None;
        }
        let ivt = Ivt {
            tag: b[0],
            length: u16::from_be_bytes([b[1], b[2]]),
            version: b[3],
            entry: le32(b, 4),
            reserved1: le32(b, 8),
            dcd: le32(b, 12),
            boot_data: le32(b, 16),
            self_addr: le32(b, 20),
            csf: le32(b, 24),
            reserved2: le32(b, 28),
        };
        (ivt.tag == 0xd1 && ivt.length == 32 && (0x40..=0x43).contains(&ivt.version)).then_some(ivt)
    }

    /// Offset, from the IVT, of a structure the IVT points at (`addr - self`), if it lies
    /// after the IVT within `limit` bytes.
    pub fn offset_of(&self, addr: u32, limit: usize) -> Option<usize> {
        let off = addr.checked_sub(self.self_addr)? as usize;
        (off < limit).then_some(off)
    }
}

/// The boot data the IVT points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootData {
    pub start: u32,
    pub length: u32,
    pub plugin: u32,
}

impl BootData {
    pub fn parse(b: &[u8]) -> Option<BootData> {
        (b.len() >= 12).then(|| BootData { start: le32(b, 0), length: le32(b, 4), plugin: le32(b, 8) })
    }
}

/// A DCD header (tag 0xD2, big-endian length, version).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DcdHeader {
    pub tag: u8,
    pub length: u16,
    pub version: u8,
}

impl DcdHeader {
    pub fn parse(b: &[u8]) -> Option<DcdHeader> {
        if b.len() < 4 {
            return None;
        }
        let h = DcdHeader { tag: b[0], length: u16::from_be_bytes([b[1], b[2]]), version: b[3] };
        (h.tag == 0xd2).then_some(h)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A synthetic FCB as U-Boot's `fill_fcb` would make it for a 2048+64 chip.
    pub fn synthetic_fcb(fw1: u32, fw2: u32, pages1: u32, pages2: u32) -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        let mut put = |i: usize, v: u32| b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        put(1, FCB_FINGERPRINT);
        put(2, 0x0100_0000);
        put(5, 2048);
        put(6, 2112);
        put(7, 64);
        put(11, 2); // BCH4
        put(12, 512);
        put(13, 512);
        put(14, 2);
        put(15, 36);
        put(16, 3);
        put(26, fw1);
        put(27, fw2);
        put(28, pages1);
        put(29, pages2);
        put(30, 256);
        put(31, 1992);
        put(32, 4);
        put(33, 2048);
        b[12..16].copy_from_slice(&[80, 60, 25, 6]);
        let c = Fcb::expected_checksum(&b);
        b[0..4].copy_from_slice(&c.to_le_bytes());
        b
    }

    #[test]
    fn fcb_fields() {
        let b = synthetic_fcb(768, 4736, 100, 50);
        let f = Fcb::parse(&b).unwrap();
        assert_eq!(f.checksum, Fcb::expected_checksum(&b));
        assert_eq!(f.firmware1_starting_page, 768);
        assert_eq!(f.pages_in_firmware2, 50);
        assert_eq!(f.dbbt_search_area_start, 256);
        let g = f.geometry();
        assert_eq!((g.meta, g.ecc0, g.eccn, g.nblocks, g.gf), (36, 4, 4, 3, 13));
        assert_eq!(g.bbm_swap, Some((1992, 4)));
        assert_eq!(g.bbm_swap, g.bbm_position(2048));
        assert!(f.nonzero_reserved.is_empty());
        let mut bad = b.clone();
        bad[4] = b'X';
        assert!(Fcb::parse(&bad).is_none());
    }

    #[test]
    fn ivt_and_friends() {
        let mut b = vec![0u8; 64];
        b[0..4].copy_from_slice(&[0xd1, 0x00, 0x20, 0x40]);
        b[4..8].copy_from_slice(&0x8780_0000u32.to_le_bytes());
        b[12..16].copy_from_slice(&0x877f_f42cu32.to_le_bytes());
        b[16..20].copy_from_slice(&0x877f_f420u32.to_le_bytes());
        b[20..24].copy_from_slice(&0x877f_f400u32.to_le_bytes());
        let ivt = Ivt::parse(&b).unwrap();
        assert_eq!(ivt.csf, 0);
        assert_eq!(ivt.offset_of(ivt.boot_data, 4096), Some(0x20));
        assert_eq!(ivt.offset_of(0x1000, 4096), None);
        b[2] = 0x21;
        assert!(Ivt::parse(&b).is_none());
        assert_eq!(
            DcdHeader::parse(&[0xd2, 0x01, 0xe8, 0x41]),
            Some(DcdHeader { tag: 0xd2, length: 0x1e8, version: 0x41 })
        );
        let mut list = vec![0u8; 2048];
        list[4] = 2;
        list[8] = 7;
        list[12..16].copy_from_slice(&2018u32.to_le_bytes());
        assert_eq!(Dbbt::parse_list(&list), Some(vec![7, 2018]));
    }
}
