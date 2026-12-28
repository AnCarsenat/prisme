//! The whole analysis on synthetic images, built in memory from the documented structures
//! (no byte of any real calculator's flash).

use crate::analysis::{analyse, BlockState, MarkerCause};
use crate::flash::{Chip, Flash, MemFlash};
use crate::geometry::{encode_page, Geometry};
use crate::report::render;
use crate::structs::tests::synthetic_fcb;
use crate::structs::{Fcb, DBBT_FINGERPRINT};

const BLOCKS: u32 = 48;
const FW1: u32 = 12 * 64;
const FW2: u32 = 24 * 64 + 5;
const FACTORY_BAD: u32 = 30;
const OTHER_USED: u32 = 9;

fn fw_image(pages: u32, entry: u32, csf: u32) -> Vec<u8> {
    let mut b = vec![0u8; pages as usize * 2048];
    let base = 0x8780_0000u32;
    let ivt_at = 0x400usize;
    let self_addr = base + ivt_at as u32;
    let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(ivt_at + 4, entry);
    put(ivt_at + 12, self_addr + 0x2c); // DCD
    put(ivt_at + 16, self_addr + 0x20); // boot data
    put(ivt_at + 20, self_addr);
    put(ivt_at + 24, csf);
    put(ivt_at + 0x20, base);
    put(ivt_at + 0x24, pages * 2048);
    b[ivt_at..ivt_at + 4].copy_from_slice(&[0xd1, 0x00, 0x20, 0x40]);
    b[ivt_at + 0x2c..ivt_at + 0x30].copy_from_slice(&[0xd2, 0x00, 0x10, 0x41]);
    // Some non-zero content after the headers.
    for (i, x) in b.iter_mut().enumerate().skip(0x800) {
        *x = (i % 253) as u8;
    }
    b
}

fn build() -> (MemFlash, Vec<u8>) {
    let chip = Chip::g2(BLOCKS);
    let mut f = MemFlash::erased(chip);
    let fcb_bytes = synthetic_fcb(FW1, FW2, 70, 3);
    let fcb = Fcb::parse(&fcb_bytes).unwrap();
    let fg = Geometry::fcb_imx6ul();
    let fc = fg.codes().unwrap();
    for k in 0..4u32 {
        let mut raw = encode_page(&fg, &fc, &[0u8; 32], &fcb_bytes, 2112);
        // The FCB layout ends at byte 1576; a writer that programs the rest as 0x00 makes
        // the marker byte at 2048 read as "bad" to a marker scan.
        for b in raw.iter_mut().skip(1576) {
            *b = 0x00;
        }
        if k == 1 {
            raw[40] ^= 0x10; // one corrected bit in the second copy
        }
        f.put(k * 64, &raw);
    }
    let g = fcb.geometry();
    let gc = g.codes().unwrap();
    // DBBT copies at pages 256 + k * 64, list 4 pages later.
    for k in 0..4u32 {
        let mut hdr = vec![0u8; 2048];
        hdr[4..8].copy_from_slice(&DBBT_FINGERPRINT.to_le_bytes());
        hdr[8..12].copy_from_slice(&0x0100_0000u32.to_le_bytes());
        hdr[16..20].copy_from_slice(&1u32.to_le_bytes());
        f.put(256 + k * 64, &encode_page(&g, &gc, &[0xff; 36], &hdr, 2112));
        let mut l = vec![0u8; 2048];
        l[4..8].copy_from_slice(&1u32.to_le_bytes());
        l[8..12].copy_from_slice(&FACTORY_BAD.to_le_bytes());
        f.put(256 + k * 64 + 4, &encode_page(&g, &gc, &[0xff; 36], &l, 2112));
    }
    // Firmware 1 (70 pages from block 12), firmware 2 (3 pages from block 24, page 5).
    for (start, pages, csf) in [(FW1, 70u32, 0u32), (FW2, 3, 0x8790_0000)] {
        let img = fw_image(pages, 0x8780_1000, csf);
        for p in 0..pages {
            let chunk = &img[p as usize * 2048..(p as usize + 1) * 2048];
            let mut raw = encode_page(&g, &gc, &[0xff; 36], chunk, 2112);
            if start == FW1 && p == 10 {
                raw[300] ^= 0x03; // two corrected bits
            }
            f.put(start + p, &raw);
        }
    }
    // A written page whose metadata byte 0 is not 0xFF: the swap puts it at byte 2048.
    let page = encode_page(&g, &gc, &[0x12; 36], &[0x34; 2048], 2112);
    f.put(OTHER_USED * 64, &page);
    // A factory bad block: marker 0x00, content zeros.
    let zero = vec![0u8; 2112];
    f.put(FACTORY_BAD * 64, &zero);
    // A used block late in the chip, raw bytes only.
    let mut junk = vec![0xffu8; 2112];
    junk[5] = 0;
    f.put(40 * 64 + 3, &junk);
    (f, fcb_bytes)
}

#[test]
fn finds_everything_in_a_synthetic_image() {
    let (mut f, _) = build();
    let a = analyse(&mut f, 16).unwrap();

    // FCB: four copies, one block apart, all agreeing; one corrected bit in copy 2.
    assert_eq!(a.fcb_copies.len(), 4);
    assert_eq!(a.stride, 64);
    assert!(a.fcb_copies.iter().all(|c| c.checksum_ok && c.same_as_first));
    assert_eq!(a.fcb_copies[1].corrected, 1);
    let fcb = a.fcb().unwrap();
    assert_eq!(fcb.firmware1_starting_page, FW1);

    // DBBT: four copies, listing the factory bad block.
    assert_eq!(a.dbbt.len(), 4);
    assert_eq!(a.dbbt_bad, vec![FACTORY_BAD]);

    // Firmware extents and headers.
    let f1 = &a.firmware[0];
    assert_eq!(f1.blocks, vec![12, 13]);
    assert_eq!(f1.ecc.pages, 70);
    assert_eq!(f1.ecc.corrected_bits, 2);
    assert_eq!(f1.ecc.uncorrectable, 0);
    let (off, ivt) = f1.ivt.as_ref().unwrap();
    assert_eq!(*off, 0x400);
    assert_eq!(ivt.entry, 0x8780_1000);
    assert_eq!(f1.signed(), Some(false));
    assert_eq!(f1.boot_data.as_ref().unwrap().length, 70 * 2048);
    assert_eq!(f1.dcd.as_ref().unwrap().length, 0x10);
    let f2 = &a.firmware[1];
    assert_eq!(f2.blocks, vec![24]);
    assert_eq!(f2.signed(), Some(true));

    // Bad blocks: FCB copies and a written page explained, the zeroed block bad.
    let cause = |b: u32| a.marked.iter().find(|m| m.block == b).map(|m| m.cause.clone());
    for b in 0..4 {
        assert_eq!(cause(b), Some(MarkerCause::FcbCopy));
    }
    assert_eq!(cause(OTHER_USED), Some(MarkerCause::WrittenPage));
    assert_eq!(cause(FACTORY_BAD), Some(MarkerCause::Bad));
    assert_eq!(a.true_bad, vec![FACTORY_BAD]);

    // Boot area: block 9 is outside every structure; Linux's layout fails on written pages.
    let other = a.regions.iter().find(|r| r.name.starts_with("boot area")).unwrap();
    assert!(other.used_blocks.contains(&OTHER_USED));
    assert_eq!(other.ecc.uncorrectable, 0);
    assert_eq!(a.regions[0].ecc.pages, 4);
    assert_eq!(a.regions[0].ecc.uncorrectable, 0);
    assert!(a.linux_ecc.uncorrectable > 0);
    // Every written page fails with Linux's layout, except the FCB copies: BCH40's generator
    // has BCH8's as a factor (both over GF(2^13)), and an FCB page is a run of BCH40 codewords
    // followed by zeros, so Linux's blocks see BCH8 codewords (one bit flipped in copy 2).
    assert_eq!(a.linux_ecc.uncorrectable, a.linux_ecc.written() - 4, "{:?}", a.linux_ecc);
    assert_eq!((a.linux_ecc.clean, a.linux_ecc.corrected_pages), (3, 1));

    // Map.
    assert_eq!(a.map[0], BlockState::Used);
    assert_eq!(a.map[FACTORY_BAD as usize], BlockState::Bad);
    assert_eq!(a.map[40], BlockState::Used);
    assert_eq!(a.map[41], BlockState::Erased);
    assert!(a.ranges().contains(&(41, BLOCKS - 1, BlockState::Erased)));

    let text = render(&a, Some(&[0, 1, 2, 3, FACTORY_BAD]));
    assert!(text.contains("true bad blocks:   30"));
    assert!(text.contains("CSF 0x00000000 (none: not signed)"));
    assert!(text.contains("NOT free for Pr1sme"));
}

#[test]
fn a_differing_or_broken_copy_is_reported() {
    let (mut f, fcb_bytes) = build();
    // Copy 3: a field changed, checksum recomputed: still an FCB, but it differs.
    let mut other = fcb_bytes.clone();
    other[28 * 4] ^= 1;
    let c = Fcb::expected_checksum(&other);
    other[0..4].copy_from_slice(&c.to_le_bytes());
    let fg = Geometry::fcb_imx6ul();
    let fc = fg.codes().unwrap();
    f.put(128, &encode_page(&fg, &fc, &[0; 32], &other, 2112));
    // Copy 4: checksum wrong.
    let mut broken = fcb_bytes;
    broken[0] ^= 0xff;
    f.put(192, &encode_page(&fg, &fc, &[0; 32], &broken, 2112));
    let a = analyse(&mut f, 0).unwrap();
    assert_eq!(a.fcb_copies.len(), 4);
    assert!(!a.fcb_copies[2].same_as_first);
    assert!(!a.fcb_copies[3].checksum_ok);
    let text = render(&a, None);
    assert!(text.contains("DIFFERS from the first copy"));
    assert!(text.contains("checksum WRONG"));
}

#[test]
fn an_erased_chip_has_no_structures() {
    let mut f = MemFlash::erased(Chip::g2(8));
    let a = analyse(&mut f, 4).unwrap();
    assert!(a.fcb_copies.is_empty());
    assert!(a.fcb().is_none());
    assert!(a.firmware.is_empty());
    assert!(a.map.iter().all(|s| *s == BlockState::Erased));
    assert_eq!(a.linux_ecc.erased, 4 * 64);
    assert!(render(&a, None).contains("no FCB found"));
    // The page reader refuses to read past the end.
    assert!(f.page(8 * 64).is_err());
}
