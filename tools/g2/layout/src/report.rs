//! The text report.

use std::fmt::Write;

use crate::analysis::{Analysis, BlockState, EccCount, MarkerCause};
use crate::structs::Fcb;

fn list(v: &[u32]) -> String {
    if v.is_empty() {
        "none".into()
    } else {
        v.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
    }
}

/// Collapses a sorted list of blocks into ranges ("8..11, 14").
pub fn ranges(v: impl IntoIterator<Item = u32>) -> String {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for b in v {
        match out.last_mut() {
            Some((_, last)) if *last + 1 == b => *last = b,
            _ => out.push((b, b)),
        }
    }
    if out.is_empty() {
        return "none".into();
    }
    out.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}..{b}") }).collect::<Vec<_>>().join(", ")
}

fn ecc(e: &EccCount) -> String {
    format!(
        "{} pages: {} written ({} clean, {} with corrected bits [{} bits, at most {} in one ECC block], {} not correctable), {} erased",
        e.pages,
        e.written(),
        e.clean,
        e.corrected_pages,
        e.corrected_bits,
        e.max_per_chunk,
        e.uncorrectable,
        e.erased
    )
}

fn bch(level: u32) -> String {
    format!("{level} (BCH{})", level * 2)
}

fn fcb_fields(out: &mut String, f: &Fcb) {
    let mut row = |name: &str, v: String| {
        let _ = writeln!(out, "    {name:<34} {v}");
    };
    row("Fingerprint", format!("{:#010x} (\"FCB \")", f.fingerprint));
    row("Version", format!("{:#010x}", f.version));
    row("Checksum", format!("{:#010x}", f.checksum));
    row("Timing (setup/hold/addr/sample)", format!("{:?}", f.timing));
    row("App timing (NAND/tREA/tRLOH/tRHOH)", format!("{:?}", f.app_timing));
    row("PageDataSize", f.page_size.to_string());
    row("TotalPageSize", f.total_page_size.to_string());
    row("SectorsPerBlock", f.sectors_per_block.to_string());
    row("NumberOfNANDs / TotalInternalDie", format!("{} / {}", f.nr_nand, f.nr_die));
    row("CellType", f.cell_type.to_string());
    row("EccBlock0EccType", bch(f.ecc_block0_type));
    row("EccBlockNEccType", bch(f.ecc_block_n_type));
    row("EccBlock0Size", f.ecc_block0_size.to_string());
    row("EccBlockNSize", f.ecc_block_n_size.to_string());
    row("MetadataBytes", f.metadata_bytes.to_string());
    row("NumEccBlocksPerPage", format!("{} (+ block 0)", f.num_ecc_blocks));
    row("BCH_Type", format!("{} (GF(2^{}))", f.bch_type, if f.bch_type == 1 { 14 } else { 13 }));
    row("EraseThreshold", f.erase_threshold.to_string());
    row("SDK ECC copies", format!("{:?}", f.sdk));
    row("BootPatch / PatchSectors", format!("{} / {}", f.boot_patch, f.patch_sectors));
    row("Firmware1_startingPage", f.firmware1_starting_page.to_string());
    row("Firmware2_startingPage", f.firmware2_starting_page.to_string());
    row("PagesInFirmware1", f.pages_in_firmware1.to_string());
    row("PagesInFirmware2", f.pages_in_firmware2.to_string());
    row("DBBTSearchAreaStartAddress", f.dbbt_search_area_start.to_string());
    row("BadBlockMarkerByte", f.bad_block_marker_byte.to_string());
    row("BadBlockMarkerStartBit", f.bad_block_marker_start_bit.to_string());
    row("BBMarkerPhysicalOffset", f.bb_marker_physical_offset.to_string());
    row("DISBBM", format!("{} ({})", f.disbbm, if f.disbbm == 0 { "marker swap on" } else { "marker swap off" }));
    row("BBMarkerPhysicalOffsetInSpareData", f.bbm_spare_offset.to_string());
    row("TM timing (8 words)", format!("{:?}", f.tm));
    row(
        "ONFI sync enable/speed/data",
        format!("{} / {} / {}", f.onfi_sync_enable, f.onfi_sync_speed, f.onfi_sync_nand_data),
    );
    row("DISBBM_Search / _SearchLimit", format!("{} / {}", f.disbbm_search, f.disbbm_search_limit));
    row("ReadRetryEnable", f.read_retry_enable.to_string());
    row(
        "Randomizer",
        "none: struct fcb_block has no randomizer field, and the 6UL/ULL FCB is read without one (U-Boot imx6ul_plat_config)".into(),
    );
    row(
        "Reserved words not zero",
        if f.nonzero_reserved.is_empty() {
            "none".into()
        } else {
            f.nonzero_reserved.iter().map(|(o, v)| format!("@{o}={v:#x}")).collect::<Vec<_>>().join(" ")
        },
    );
}

/// The report. `linux_bad`: Linux's bad-block list from the backup's manifest, if given.
pub fn render(a: &Analysis, linux_bad: Option<&[u32]>) -> String {
    let mut o = String::new();
    let c = a.chip;
    let ppb = c.pages_per_block;
    let _ = writeln!(
        o,
        "Pr1sme G2 NAND layout (phase 2, read-only analysis of a raw image)\n  chip: {} blocks x {} pages x ({} + {}) bytes\n",
        c.blocks, ppb, c.data, c.spare
    );

    let _ = writeln!(
        o,
        "== FCB (searched: every page of blocks 0..{})",
        crate::analysis::FCB_SEARCH_BLOCKS.min(c.blocks) - 1
    );
    if a.fcb_copies.is_empty() {
        let _ = writeln!(o, "  no FCB found");
    }
    for f in &a.fcb_copies {
        let _ = writeln!(
            o,
            "  copy at page {} (block {}, page {}): ECC {}, checksum {}, {}",
            f.page,
            f.page / ppb,
            f.page % ppb,
            if f.corrected == 0 { "clean".to_string() } else { format!("{} bits corrected", f.corrected) },
            if f.checksum_ok { "ok" } else { "WRONG" },
            if f.same_as_first { "identical to the first copy" } else { "DIFFERS from the first copy" }
        );
    }
    if !a.fcb_copies.is_empty() {
        let _ = writeln!(
            o,
            "  {} copies, {} pages apart (FCB layout: 32 metadata bytes, 8 x 128 bytes, BCH40 over GF(2^13))",
            a.fcb_copies.len(),
            a.stride
        );
    }
    if let Some(f) = a.fcb() {
        let _ = writeln!(o, "  fields (first copy):");
        fcb_fields(&mut o, f);
        let g = f.geometry();
        let _ = writeln!(
            o,
            "  page layout from the FCB: {} metadata bytes, block 0 = {} bytes BCH{}, {} further blocks of {} bytes BCH{}, GF(2^{}): {} of {} bytes used; Linux's swap rule gives byte/bit {:?} for it (FCB: {}/{})",
            g.meta,
            g.data0,
            g.ecc0,
            g.nblocks,
            g.datan,
            g.eccn,
            g.gf,
            g.bytes(),
            c.raw(),
            g.bbm_position(c.data),
            f.bad_block_marker_byte,
            f.bad_block_marker_start_bit
        );
    }

    let _ = writeln!(o, "\n== DBBT");
    if a.dbbt.is_empty() {
        let _ = writeln!(o, "  no DBBT found in the search area");
    }
    for d in &a.dbbt {
        let _ = writeln!(
            o,
            "  copy at page {} (block {}): version {:#010x}, DBBTNumOfPages {}, ECC {}; bad blocks listed: {}",
            d.page,
            d.page / ppb,
            d.header.version,
            d.header.dbbt_pages,
            if d.corrected == 0 { "clean".to_string() } else { format!("{} bits corrected", d.corrected) },
            match &d.list {
                Some(l) => list(l),
                None => "(list page not readable)".into(),
            }
        );
    }

    let _ = writeln!(o, "\n== Boot images (as the FCB places them; only documented header fields)");
    for f in &a.firmware {
        let _ = writeln!(
            o,
            "  firmware {}: pages {}..{} ({} pages), blocks {}{}",
            f.index,
            f.start_page,
            f.start_page + f.pages.saturating_sub(1),
            f.pages,
            ranges(f.blocks.iter().copied()),
            if f.skipped.is_empty() { String::new() } else { format!(" (skipped as bad: {})", list(&f.skipped)) }
        );
        let _ = writeln!(o, "    ECC with the FCB's layout: {}", ecc(&f.ecc));
        match &f.ivt {
            None => {
                let _ = writeln!(o, "    no IVT at 0x400, 0 or 0x1000 of its first page");
            }
            Some((off, i)) => {
                let _ = writeln!(
                    o,
                    "    IVT at byte {:#x}: tag {:#04x}, length {}, version {:#04x}; entry {:#010x}, DCD {:#010x}, boot data {:#010x}, self {:#010x}, CSF {:#010x} ({}), reserved {:#x}/{:#x}",
                    off,
                    i.tag,
                    i.length,
                    i.version,
                    i.entry,
                    i.dcd,
                    i.boot_data,
                    i.self_addr,
                    i.csf,
                    if i.csf == 0 {
                        "none: not signed"
                    } else {
                        "present: signed"
                    },
                    i.reserved1,
                    i.reserved2
                );
                match &f.boot_data {
                    Some(b) => {
                        let _ = writeln!(
                            o,
                            "    boot data: start {:#010x}, length {} bytes ({} pages), plugin {}",
                            b.start,
                            b.length,
                            (b.length as usize).div_ceil(c.data),
                            b.plugin
                        );
                    }
                    None => {
                        let _ = writeln!(o, "    boot data: not found where the IVT points");
                    }
                }
                match (&f.dcd, i.dcd) {
                    (_, 0) => {
                        let _ = writeln!(o, "    DCD: none (pointer 0)");
                    }
                    (Some(d), _) => {
                        let _ = writeln!(
                            o,
                            "    DCD header: tag {:#04x}, length {} bytes, version {:#04x}",
                            d.tag, d.length, d.version
                        );
                    }
                    (None, _) => {
                        let _ = writeln!(o, "    DCD: no DCD header where the IVT points");
                    }
                }
            }
        }
    }

    let _ = writeln!(
        o,
        "\n== ECC of the boot area (blocks 0..{}) with the FCB's layout",
        a.boot_end_block.saturating_sub(1)
    );
    for r in &a.regions {
        let _ = writeln!(o, "  {:<38} {}", r.name, ecc(&r.ecc));
        if r.name.starts_with("boot area") && !r.used_blocks.is_empty() {
            let _ = writeln!(o, "  {:<38} blocks holding written pages: {}", "", ranges(r.used_blocks.iter().copied()));
        }
    }
    let _ = writeln!(
        o,
        "  Linux's layout (10 metadata bytes, BCH8 per 512 bytes), blocks 0..{}: {}",
        a.linux_blocks.saturating_sub(1),
        ecc(&a.linux_ecc)
    );

    let _ = writeln!(o, "\n== Bad blocks");
    for m in &a.marked {
        let _ = writeln!(
            o,
            "  block {}: marker bytes (pages 0, 1) {:#04x} {:#04x}: {}",
            m.block,
            m.markers[0],
            m.markers[1],
            match m.cause {
                MarkerCause::FcbCopy =>
                    "an FCB copy (its layout ends before the spare area; the byte was programmed with it): NOT a bad block",
                MarkerCause::WrittenPage =>
                    "a page that decodes cleanly with the FCB's layout (swap: the byte is metadata): NOT a bad block",
                MarkerCause::Bad => "no readable page: BAD (factory or marked)",
            }
        );
    }
    let _ = writeln!(o, "  DBBT lists:        {}", list(&a.dbbt_bad));
    if let Some(l) = linux_bad {
        let _ = writeln!(o, "  Linux's table:     {}", list(l));
    }
    let _ = writeln!(o, "  true bad blocks:   {}", list(&a.true_bad));
    let _ = writeln!(
        o,
        "  Linux flash BBT:   {}",
        if a.bbt_signatures.is_empty() {
            "no Bbt0/1tbB signature in the last four blocks".to_string()
        } else {
            a.bbt_signatures.iter().map(|(b, s)| format!("{s} in block {b}")).collect::<Vec<_>>().join(", ")
        }
    );

    let _ = writeln!(o, "\n== Blocks: erased (every byte 0xFF, spare included) / used / bad");
    let count = |s: BlockState| a.map.iter().filter(|x| **x == s).count();
    let _ = writeln!(
        o,
        "  erased {}, used {}, bad {}",
        count(BlockState::Erased),
        count(BlockState::Used),
        count(BlockState::Bad)
    );
    for (first, last, s) in a.ranges() {
        let _ = writeln!(
            o,
            "  {:>5}..{:<5} {:>5} blocks  {}",
            first,
            last,
            last - first + 1,
            match s {
                BlockState::Erased => "erased",
                BlockState::Used => "used",
                BlockState::Bad => "bad",
            }
        );
    }
    let _ = writeln!(
        o,
        "  Erased blocks may still belong to HP OS's storage (free space it manages, reserved\n  areas): they are NOT free for Pr1sme. Nothing here interprets HP's own formats."
    );
    o
}
