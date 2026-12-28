//! The analysis of one raw image: FCB copies, DBBT, boot image extents and their IVT headers,
//! the ECC of the boot area with the FCB's layout, bad blocks, and an erased/used map.
//!
//! Everything is read from the image; nothing is written anywhere.

use std::collections::BTreeSet;
use std::io;

use crate::flash::{Chip, Flash};
use crate::geometry::{decode_page, ChunkStatus, Codes, Geometry, PageDecode};
use crate::structs::{BootData, Dbbt, DcdHeader, Fcb, Ivt, IVT_OFFSET_NAND};

/// How many blocks at the start of the chip are searched for FCB copies (every page).
pub const FCB_SEARCH_BLOCKS: u32 = 16;

/// ECC counts over a set of pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EccCount {
    pub pages: u32,
    pub erased: u32,
    pub clean: u32,
    /// Pages with at least one corrected bit (erased pages with bit flips included).
    pub corrected_pages: u32,
    pub corrected_bits: u32,
    pub uncorrectable: u32,
    /// The most bits corrected in one ECC block.
    pub max_per_chunk: u32,
}

impl EccCount {
    pub fn add(&mut self, d: &PageDecode) {
        self.pages += 1;
        let bits = d.corrected();
        if d.uncorrectable() {
            self.uncorrectable += 1;
        } else if d.erased() {
            self.erased += 1;
        } else if bits == 0 {
            self.clean += 1;
        }
        if bits > 0 && !d.uncorrectable() {
            self.corrected_pages += 1;
            self.corrected_bits += bits;
        }
        for c in &d.chunks {
            if let ChunkStatus::Corrected(n) | ChunkStatus::Erased(n) = c {
                self.max_per_chunk = self.max_per_chunk.max(*n);
            }
        }
    }
    /// Written pages (not erased).
    pub fn written(&self) -> u32 {
        self.pages - self.erased
    }
}

/// One FCB copy found.
#[derive(Debug, Clone)]
pub struct FcbCopy {
    pub page: u32,
    pub corrected: u32,
    pub checksum_ok: bool,
    /// Its 1024 bytes equal those of the first copy.
    pub same_as_first: bool,
    pub fcb: Fcb,
}

/// One DBBT copy found.
#[derive(Debug, Clone)]
pub struct DbbtCopy {
    pub page: u32,
    pub corrected: u32,
    pub header: Dbbt,
    /// The bad blocks listed (when `dbbt_pages` > 0 and the list page decodes).
    pub list: Option<Vec<u32>>,
}

/// One boot image, as the FCB places it.
#[derive(Debug, Clone)]
pub struct Firmware {
    pub index: u8,
    pub start_page: u32,
    pub pages: u32,
    /// Blocks the ROM would read it from (bad blocks of the DBBT skipped).
    pub blocks: Vec<u32>,
    /// Blocks skipped as bad.
    pub skipped: Vec<u32>,
    /// The IVT and its byte offset in the image's first pages.
    pub ivt: Option<(usize, Ivt)>,
    pub boot_data: Option<BootData>,
    pub dcd: Option<DcdHeader>,
    pub ecc: EccCount,
}

impl Firmware {
    /// Whether the IVT points at a CSF (a signed image).
    pub fn signed(&self) -> Option<bool> {
        self.ivt.as_ref().map(|(_, i)| i.csf != 0)
    }
}

/// A region of the boot area and its ECC counts.
#[derive(Debug, Clone)]
pub struct Region {
    pub name: &'static str,
    pub ecc: EccCount,
    /// Blocks of this region that hold written pages.
    pub used_blocks: BTreeSet<u32>,
}

/// Why a block's marker byte is not 0xFF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerCause {
    /// An FCB copy: the FCB layout ends before the spare area; the byte was written with it.
    FcbCopy,
    /// The page decodes cleanly with the FCB's layout: with the swap, the byte at the start of
    /// the spare area is metadata byte 0 of a written page, not a marker.
    WrittenPage,
    /// No valid page (an all-0x00 page does not count as one): a bad-block marker, factory
    /// or marked later.
    Bad,
}

/// A block whose physical marker byte (page 0 or 1, at the FCB's `BBMarkerPhysicalOffset`)
/// is not 0xFF.
#[derive(Debug, Clone)]
pub struct Marked {
    pub block: u32,
    pub markers: [u8; 2],
    pub cause: MarkerCause,
}

/// State of a block in the coarse map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockState {
    /// Every byte of every page (data and spare) is 0xFF.
    Erased,
    Used,
    Bad,
}

/// The analysis.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub chip: Chip,
    pub fcb_copies: Vec<FcbCopy>,
    /// Pages between copies (the observed search stride), and the number of copies.
    pub stride: u32,
    pub dbbt: Vec<DbbtCopy>,
    pub firmware: Vec<Firmware>,
    /// End (exclusive) of the boot area analysed with the FCB's layout.
    pub boot_end_block: u32,
    pub regions: Vec<Region>,
    /// Linux's layout (metadata 10, BCH8/512) over the first `linux_blocks` blocks.
    pub linux_blocks: u32,
    pub linux_ecc: EccCount,
    pub marked: Vec<Marked>,
    pub dbbt_bad: Vec<u32>,
    pub true_bad: Vec<u32>,
    pub map: Vec<BlockState>,
    /// Linux flash-BBT signatures found (block, which).
    pub bbt_signatures: Vec<(u32, &'static str)>,
}

impl Analysis {
    /// The FCB the ROM would use (the first copy with a good checksum).
    pub fn fcb(&self) -> Option<&Fcb> {
        self.fcb_copies.iter().find(|c| c.checksum_ok).map(|c| &c.fcb)
    }

    /// The map as ranges (first block, last block, state).
    pub fn ranges(&self) -> Vec<(u32, u32, BlockState)> {
        let mut out: Vec<(u32, u32, BlockState)> = Vec::new();
        for (b, s) in self.map.iter().enumerate() {
            let b = b as u32;
            match out.last_mut() {
                Some((_, last, st)) if *st == *s && *last + 1 == b => *last = b,
                _ => out.push((b, b, *s)),
            }
        }
        out
    }
}

/// Linux's `gpmi-nand` layout for the G2's chip (the backup's manifest: `ecc_strength=8`,
/// `ecc_step_size=512`; legacy geometry: 10 metadata bytes, swap on).
pub fn linux_geometry() -> Geometry {
    let mut g = Geometry { meta: 10, data0: 512, datan: 512, ecc0: 8, eccn: 8, nblocks: 3, gf: 13, bbm_swap: None };
    g.bbm_swap = g.bbm_position(2048);
    g
}

fn all_ff(b: &[u8]) -> bool {
    b.iter().all(|x| *x == 0xff)
}

struct Decoder {
    geometry: Geometry,
    codes: Codes,
}

impl Decoder {
    fn new(geometry: Geometry) -> io::Result<Decoder> {
        let codes = geometry.codes().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.0))?;
        Ok(Decoder { geometry, codes })
    }
    fn decode(&self, raw: &[u8]) -> PageDecode {
        decode_page(&self.geometry, &self.codes, raw)
    }
}

fn find_fcbs(flash: &mut dyn Flash) -> io::Result<Vec<FcbCopy>> {
    let chip = flash.chip();
    let dec = Decoder::new(Geometry::fcb_imx6ul())?;
    let mut out: Vec<FcbCopy> = Vec::new();
    let mut first: Option<Vec<u8>> = None;
    let pages = FCB_SEARCH_BLOCKS.min(chip.blocks) * chip.pages_per_block;
    let mut raw = vec![0u8; chip.raw()];
    for page in 0..pages {
        flash.read_page(page, &mut raw)?;
        if all_ff(&raw) {
            continue;
        }
        let d = dec.decode(&raw);
        if !d.good() {
            continue;
        }
        if let Some(fcb) = Fcb::parse(&d.payload) {
            let checksum_ok = fcb.checksum == Fcb::expected_checksum(&d.payload);
            let same = match &first {
                None => {
                    first = Some(d.payload.clone());
                    true
                }
                Some(f) => *f == d.payload,
            };
            out.push(FcbCopy { page, corrected: d.corrected(), checksum_ok, same_as_first: same, fcb });
        }
    }
    Ok(out)
}

/// Runs the whole analysis. `linux_blocks`: how many first blocks to decode with Linux's
/// layout too (the backup decoded 32).
pub fn analyse(flash: &mut dyn Flash, linux_blocks: u32) -> io::Result<Analysis> {
    let chip = flash.chip();
    let ppb = chip.pages_per_block;
    let fcb_copies = find_fcbs(flash)?;
    let stride = match fcb_copies.as_slice() {
        [a, b, ..] => b.page - a.page,
        _ => ppb,
    };
    let fcb = fcb_copies.iter().find(|c| c.checksum_ok).map(|c| c.fcb.clone());
    let search_count = (fcb_copies.len() as u32).max(1);

    // Raw scan: markers and erased map.
    let phy =
        fcb.as_ref().map(|f| f.bb_marker_physical_offset as usize).filter(|o| *o < chip.raw()).unwrap_or(chip.data);
    let mut map = vec![BlockState::Erased; chip.blocks as usize];
    let mut markers = vec![[0xffu8; 2]; chip.blocks as usize];
    let mut raw = vec![0u8; chip.raw()];
    for b in 0..chip.blocks {
        for p in 0..ppb {
            flash.read_page(b * ppb + p, &mut raw)?;
            if p < 2 {
                markers[b as usize][p as usize] = raw[phy];
            }
            if map[b as usize] == BlockState::Erased && !all_ff(&raw) {
                map[b as usize] = BlockState::Used;
            }
        }
    }

    let fcb_pages: BTreeSet<u32> = fcb_copies.iter().map(|c| c.page).collect();
    let dec = match &fcb {
        Some(f) => Some(Decoder::new(f.geometry())?),
        None => None,
    };

    // Bad blocks: a marker byte that is not 0xFF, explained or not.
    let mut marked = Vec::new();
    for b in 0..chip.blocks {
        let m = markers[b as usize];
        if m == [0xff, 0xff] {
            continue;
        }
        let cause = if fcb_pages.contains(&(b * ppb)) {
            MarkerCause::FcbCopy
        } else {
            let mut written = false;
            if let Some(dec) = &dec {
                for p in 0..2 {
                    if m[p as usize] != 0xff {
                        let raw = flash.page(b * ppb + p)?;
                        // An all-0x00 page is a codeword of any BCH code (and the usual
                        // way a block is marked bad): it proves nothing.
                        written |= !raw.iter().all(|x| *x == 0) && dec.decode(&raw).good();
                    }
                }
            }
            if written {
                MarkerCause::WrittenPage
            } else {
                MarkerCause::Bad
            }
        };
        marked.push(Marked { block: b, markers: m, cause });
    }

    // DBBT.
    let mut dbbt = Vec::new();
    if let (Some(f), Some(dec)) = (&fcb, &dec) {
        for k in 0..search_count {
            let page = f.dbbt_search_area_start + k * stride;
            if page >= chip.blocks * ppb {
                break;
            }
            let d = dec.decode(&flash.page(page)?);
            if !d.good() {
                continue;
            }
            if let Some(header) = Dbbt::parse(&d.payload) {
                let list = if header.dbbt_pages > 0 && page + 4 < chip.blocks * ppb {
                    let l = dec.decode(&flash.page(page + 4)?);
                    if l.good() {
                        Dbbt::parse_list(&l.payload)
                    } else {
                        None
                    }
                } else if header.dbbt_pages == 0 {
                    Some(Vec::new())
                } else {
                    None
                };
                dbbt.push(DbbtCopy { page, corrected: d.corrected(), header, list });
            }
        }
    }
    let dbbt_bad: Vec<u32> = dbbt.iter().find_map(|d| d.list.clone()).unwrap_or_default();
    let mut true_bad: BTreeSet<u32> = dbbt_bad.iter().copied().collect();
    true_bad.extend(marked.iter().filter(|m| m.cause == MarkerCause::Bad).map(|m| m.block));
    for b in &true_bad {
        if let Some(s) = map.get_mut(*b as usize) {
            *s = BlockState::Bad;
        }
    }

    // Boot images.
    let mut firmware = Vec::new();
    if let (Some(f), Some(dec)) = (&fcb, &dec) {
        let rom_bad: BTreeSet<u32> = dbbt_bad.iter().copied().collect();
        for (index, start, pages) in [
            (1u8, f.firmware1_starting_page, f.pages_in_firmware1),
            (2u8, f.firmware2_starting_page, f.pages_in_firmware2),
        ] {
            let mut fw = Firmware {
                index,
                start_page: start,
                pages,
                blocks: Vec::new(),
                skipped: Vec::new(),
                ivt: None,
                boot_data: None,
                dcd: None,
                ecc: EccCount::default(),
            };
            let mut stream = Vec::new();
            let mut p = start;
            let mut left = pages;
            while left > 0 && p < chip.blocks * ppb {
                let b = p / ppb;
                if rom_bad.contains(&b) {
                    fw.skipped.push(b);
                    p = (b + 1) * ppb;
                    continue;
                }
                if fw.blocks.last() != Some(&b) {
                    fw.blocks.push(b);
                }
                let d = dec.decode(&flash.page(p)?);
                fw.ecc.add(&d);
                if stream.len() < 16 * chip.data {
                    stream.extend_from_slice(&d.payload);
                }
                p += 1;
                left -= 1;
            }
            for off in [IVT_OFFSET_NAND, 0, 0x1000] {
                if let Some(ivt) = stream.get(off..).and_then(Ivt::parse) {
                    let limit = stream.len() - off;
                    fw.boot_data =
                        ivt.offset_of(ivt.boot_data, limit).and_then(|o| BootData::parse(&stream[off + o..]));
                    fw.dcd = if ivt.dcd == 0 {
                        None
                    } else {
                        ivt.offset_of(ivt.dcd, limit).and_then(|o| DcdHeader::parse(&stream[off + o..]))
                    };
                    fw.ivt = Some((off, ivt));
                    break;
                }
            }
            firmware.push(fw);
        }
    }

    // Boot area census with the FCB's layout.
    let fw_end = firmware.iter().filter_map(|f| f.blocks.last()).max().map(|b| b + 1).unwrap_or(0);
    let boot_end_block = fw_end.max(linux_blocks).min(chip.blocks);
    let mut regions = vec![
        Region { name: "FCB copies", ecc: EccCount::default(), used_blocks: BTreeSet::new() },
        Region { name: "FCB search area, other pages", ecc: EccCount::default(), used_blocks: BTreeSet::new() },
        Region { name: "DBBT search area", ecc: EccCount::default(), used_blocks: BTreeSet::new() },
        Region { name: "firmware 1", ecc: EccCount::default(), used_blocks: BTreeSet::new() },
        Region { name: "firmware 2", ecc: EccCount::default(), used_blocks: BTreeSet::new() },
        Region { name: "boot area, not referenced by the FCB", ecc: EccCount::default(), used_blocks: BTreeSet::new() },
    ];
    let fw_pages: Vec<BTreeSet<u32>> = firmware
        .iter()
        .map(|f| {
            let mut s = BTreeSet::new();
            let mut left = f.pages;
            for b in &f.blocks {
                let from = if *b == f.start_page / ppb { f.start_page } else { b * ppb };
                let mut p = from;
                while p < (b + 1) * ppb && left > 0 {
                    s.insert(p);
                    p += 1;
                    left -= 1;
                }
            }
            s
        })
        .collect();
    let fcb_dec = Decoder::new(Geometry::fcb_imx6ul())?;
    let linux_dec = Decoder::new(linux_geometry())?;
    let mut linux_ecc = EccCount::default();
    let search_end = search_count * stride;
    let (dbbt_from, dbbt_to) = fcb
        .as_ref()
        .map(|f| (f.dbbt_search_area_start, f.dbbt_search_area_start + search_count * stride))
        .unwrap_or((0, 0));
    for page in 0..boot_end_block * ppb {
        let raw = flash.page(page)?;
        if page < linux_blocks * ppb {
            linux_ecc.add(&linux_dec.decode(&raw));
        }
        let Some(dec) = &dec else { continue };
        let (r, d) = if fcb_pages.contains(&page) {
            (0, fcb_dec.decode(&raw))
        } else if page < search_end {
            (1, dec.decode(&raw))
        } else if (dbbt_from..dbbt_to).contains(&page) {
            (2, dec.decode(&raw))
        } else if fw_pages.first().is_some_and(|s| s.contains(&page)) {
            (3, dec.decode(&raw))
        } else if fw_pages.get(1).is_some_and(|s| s.contains(&page)) {
            (4, dec.decode(&raw))
        } else {
            (5, dec.decode(&raw))
        };
        if !d.erased() || !all_ff(&raw) {
            regions[r].used_blocks.insert(page / ppb);
        }
        regions[r].ecc.add(&d);
    }

    // Linux flash-BBT signatures (Linux `nand_bbt.c`: "Bbt0" main, "1tbB" mirror), looked for
    // in the first page of the last four blocks.
    let mut bbt_signatures = Vec::new();
    for b in chip.blocks.saturating_sub(4)..chip.blocks {
        let raw = flash.page(b * ppb)?;
        for (sig, name) in [(b"Bbt0", "Bbt0 (main)"), (b"1tbB", "1tbB (mirror)")] {
            if raw.windows(4).any(|w| w == sig) {
                bbt_signatures.push((b, name));
            }
        }
    }

    Ok(Analysis {
        chip,
        fcb_copies,
        stride,
        dbbt,
        firmware,
        boot_end_block,
        regions,
        linux_blocks: linux_blocks.min(chip.blocks),
        linux_ecc,
        marked,
        dbbt_bad,
        true_bad: true_bad.into_iter().collect(),
        map,
        bbt_signatures,
    })
}
