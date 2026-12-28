//! The new FCB: **HP's FCB with four fields changed**, its checksum recomputed, written with the
//! ROM's FCB layout (BCH40, `prisme_g2_layout::geometry::Geometry::fcb_imx6ul`) like HP's
//! (install-design §2).
//!
//! | Field (word) | HP's | Copy k of ours |
//! |---|---|---|
//! | `Firmware1_startingPage` (26) | HP's firmware 1 | `64·k + 1`: the loader, in the FCB's own block |
//! | `PagesInFirmware1` (28) | HP's | N, the loader's pages |
//! | `Firmware2_startingPage` (27) | HP's firmware 2 | **HP's firmware 1** (unchanged on the chip) |
//! | `PagesInFirmware2` (29) | HP's | HP's firmware 1's pages |
//!
//! Every other byte of the 1024 is HP's; the 32 metadata bytes too. The rest of the page
//! (after the 1576 bytes of the FCB layout, the marker byte 2048 included) is 0xFF, as U-Boot's
//! `nandbcb` writes it (owner's decision, install-design Q5): generic tools stop calling blocks
//! 0..3 bad, the ROM ignores those bytes.
//!
//! [`new_fcb_page`] checks itself: the page decodes with the FCB layout, the decoded FCB equals
//! HP's but for those four words and the checksum ([`compare`]), and re-encoding HP's own FCB
//! with the same encoder reproduces HP's stored bytes (the encoder is the one HP's writer used).

use prisme_g2_layout::geometry::{decode_page, encode_page, Geometry};
use prisme_g2_layout::structs::Fcb;

/// The words of the FCB the install changes (word index, name).
pub const CHANGED: [(usize, &str); 4] = [
    (26, "Firmware1_startingPage"),
    (27, "Firmware2_startingPage"),
    (28, "PagesInFirmware1"),
    (29, "PagesInFirmware2"),
];

/// Bytes of a raw page the FCB layout occupies.
pub const FCB_LAYOUT_BYTES: usize = 1576;

/// HP's FCB, decoded from a raw page.
#[derive(Debug, Clone)]
pub struct HpFcb {
    /// The 1024 bytes.
    pub payload: Vec<u8>,
    /// The 32 metadata bytes.
    pub meta: Vec<u8>,
    pub fcb: Fcb,
    /// Re-encoding the payload and metadata gives HP's stored layout bytes.
    pub reencodes: bool,
}

fn word(b: &[u8], w: usize) -> u32 {
    u32::from_le_bytes([b[4 * w], b[4 * w + 1], b[4 * w + 2], b[4 * w + 3]])
}
fn set_word(b: &mut [u8], w: usize, v: u32) {
    b[4 * w..4 * w + 4].copy_from_slice(&v.to_le_bytes());
}

/// Decodes HP's FCB page (raw, 2112 bytes). Refused unless it decodes cleanly, is an FCB with a
/// good checksum, and re-encodes to HP's bytes.
pub fn decode_hp(raw: &[u8]) -> Result<HpFcb, String> {
    let g = Geometry::fcb_imx6ul();
    let codes = g.codes().map_err(|e| e.0)?;
    let d = decode_page(&g, &codes, raw);
    if !d.good() {
        return Err("HP's FCB page does not decode with the ROM's FCB layout".into());
    }
    if d.corrected() > 0 {
        return Err(format!(
            "HP's FCB page needed {} bit corrections: take another backup copy (a clean read is required)",
            d.corrected()
        ));
    }
    let fcb = Fcb::parse(&d.payload).ok_or("not an FCB (fingerprint)")?;
    if fcb.checksum != Fcb::expected_checksum(&d.payload) {
        return Err("HP's FCB checksum is wrong".into());
    }
    let again = encode_page(&g, &codes, &d.meta, &d.payload, raw.len());
    let reencodes = again[..FCB_LAYOUT_BYTES] == raw[..FCB_LAYOUT_BYTES];
    Ok(HpFcb { payload: d.payload, meta: d.meta, fcb, reencodes })
}

/// The new FCB's 1024 bytes for the copy in `block` (0..3): HP's with the four words changed
/// and the checksum recomputed.
pub fn new_payload(hp: &HpFcb, block: u32, loader_pages: u32) -> Vec<u8> {
    let ppb = hp.fcb.sectors_per_block;
    let mut b = hp.payload.clone();
    set_word(&mut b, 26, block * ppb + 1);
    set_word(&mut b, 28, loader_pages);
    set_word(&mut b, 27, hp.fcb.firmware1_starting_page);
    set_word(&mut b, 29, hp.fcb.pages_in_firmware1);
    let c = Fcb::expected_checksum(&b);
    set_word(&mut b, 0, c);
    b
}

/// What differs between two FCBs' 1024 bytes: (word index, old, new) for every word.
pub fn compare(old: &[u8], new: &[u8]) -> Vec<(usize, u32, u32)> {
    (0..256).filter(|w| word(old, *w) != word(new, *w)).map(|w| (w, word(old, w), word(new, w))).collect()
}

/// The new FCB page (raw, `page_bytes`) for `block`, checked: it decodes cleanly with the FCB
/// layout to [`new_payload`], HP's metadata, and differs from HP's FCB only in the checksum and
/// the four [`CHANGED`] words.
pub fn new_fcb_page(hp: &HpFcb, block: u32, loader_pages: u32, page_bytes: usize) -> Result<Vec<u8>, String> {
    if !hp.reencodes {
        return Err(
            "re-encoding HP's FCB does not give HP's bytes: the FCB encoder is not HP's writer's; refusing".into()
        );
    }
    let g = Geometry::fcb_imx6ul();
    let codes = g.codes().map_err(|e| e.0)?;
    let payload = new_payload(hp, block, loader_pages);
    let raw = encode_page(&g, &codes, &hp.meta, &payload, page_bytes);
    if raw[FCB_LAYOUT_BYTES..].iter().any(|b| *b != 0xFF) {
        return Err("the new FCB page is not 0xFF after the FCB layout".into());
    }
    let d = decode_page(&g, &codes, &raw);
    if !d.good() || d.corrected() != 0 || d.payload != payload || d.meta != hp.meta {
        return Err(format!("the new FCB page for block {block} does not decode back to itself"));
    }
    let f = Fcb::parse(&d.payload).ok_or("the new FCB does not parse")?;
    if f.checksum != Fcb::expected_checksum(&d.payload) {
        return Err("the new FCB's checksum is wrong".into());
    }
    let diff = compare(&hp.payload, &d.payload);
    let allowed: Vec<usize> = std::iter::once(0).chain(CHANGED.iter().map(|c| c.0)).collect();
    if let Some((w, ..)) = diff.iter().find(|(w, ..)| !allowed.contains(w)) {
        return Err(format!("the new FCB differs from HP's in word {w}, which the install must not change"));
    }
    let want = [
        (26, block * hp.fcb.sectors_per_block + 1),
        (27, hp.fcb.firmware1_starting_page),
        (28, loader_pages),
        (29, hp.fcb.pages_in_firmware1),
    ];
    for (w, v) in want {
        if word(&d.payload, w) != v {
            return Err(format!("the new FCB's word {w} is {}, not {v}", word(&d.payload, w)));
        }
    }
    let same_fields = Fcb {
        checksum: 0,
        firmware1_starting_page: 0,
        firmware2_starting_page: 0,
        pages_in_firmware1: 0,
        pages_in_firmware2: 0,
        ..f.clone()
    } == Fcb {
        checksum: 0,
        firmware1_starting_page: 0,
        firmware2_starting_page: 0,
        pages_in_firmware1: 0,
        pages_in_firmware2: 0,
        ..hp.fcb.clone()
    };
    if !same_fields {
        return Err("the new FCB's fields (decoded by tools/g2/layout) differ from HP's beyond the four".into());
    }
    Ok(raw)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A synthetic FCB shaped like HP's (HARDWARE.md, "NAND layout of the stock G2"): U-Boot's
    /// field order, HP's documented values, `extra` nonzero words in the reserved area.
    pub fn synthetic_fcb(extra: &[(usize, u32)]) -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        let mut put = |i: usize, v: u32| b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        put(1, prisme_g2_layout::structs::FCB_FINGERPRINT);
        put(2, 0x0100_0000);
        put(5, 2048);
        put(6, 2112);
        put(7, 64);
        put(11, 2);
        put(12, 512);
        put(13, 512);
        put(14, 2);
        put(15, 36);
        put(16, 3);
        put(26, 768);
        put(27, 4736);
        put(28, 3918);
        put(29, 175);
        put(30, 256);
        put(31, 1992);
        put(32, 4);
        put(33, 2048);
        put(44, 34);
        for (w, v) in extra {
            put(*w, *v);
        }
        b[12..16].copy_from_slice(&[80, 60, 25, 6]);
        let c = Fcb::expected_checksum(&b);
        b[0..4].copy_from_slice(&c.to_le_bytes());
        b
    }

    /// The raw FCB page as HP's writer leaves it: the FCB layout, then 0x00 to the end of the
    /// page (the marker byte included).
    pub fn hp_page(payload: &[u8]) -> Vec<u8> {
        let g = Geometry::fcb_imx6ul();
        let codes = g.codes().unwrap();
        let mut raw = encode_page(&g, &codes, &[0u8; 32], payload, 2112);
        raw[FCB_LAYOUT_BYTES..].fill(0);
        raw
    }

    #[test]
    fn four_fields_and_the_checksum_change_nothing_else() {
        let hp_payload = synthetic_fcb(&[(100, 0xdead_beef)]);
        let hp = decode_hp(&hp_page(&hp_payload)).unwrap();
        assert!(hp.reencodes);
        assert_eq!(hp.fcb.nonzero_reserved, vec![(400, 0xdead_beef)]);
        for k in 0..4u32 {
            let raw = new_fcb_page(&hp, k, 9, 2112).unwrap();
            assert_eq!(raw[2048], 0xFF, "the marker byte is 0xFF");
            let g = Geometry::fcb_imx6ul();
            let d = decode_page(&g, &g.codes().unwrap(), &raw);
            let f = Fcb::parse(&d.payload).unwrap();
            assert_eq!(
                (f.firmware1_starting_page, f.pages_in_firmware1, f.firmware2_starting_page, f.pages_in_firmware2),
                (64 * k + 1, 9, 768, 3918)
            );
            assert_eq!(f.nonzero_reserved, hp.fcb.nonzero_reserved);
            assert_eq!(f.dbbt_search_area_start, 256);
            let diff: Vec<usize> = compare(&hp.payload, &d.payload).iter().map(|d| d.0).collect();
            assert_eq!(diff, vec![0, 26, 27, 28, 29]);
        }
    }

    #[test]
    fn refusals() {
        let hp_payload = synthetic_fcb(&[]);
        let mut raw = hp_page(&hp_payload);
        // A bit error: refused (a clean read is required).
        raw[10] ^= 1;
        assert!(decode_hp(&raw).unwrap_err().contains("corrections"));
        // Not an FCB.
        let mut other = hp_payload.clone();
        other[4] = b'X';
        assert!(decode_hp(&hp_page(&other)).is_err());
        // A bad checksum.
        let mut bad = hp_payload.clone();
        bad[0] ^= 1;
        assert!(decode_hp(&hp_page(&bad)).unwrap_err().contains("checksum"));
        // An encoder that does not reproduce HP's bytes: refused.
        let mut hp = decode_hp(&hp_page(&hp_payload)).unwrap();
        hp.reencodes = false;
        assert!(new_fcb_page(&hp, 0, 9, 2112).is_err());
    }
}
