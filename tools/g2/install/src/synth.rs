//! Synthetic chips shaped like the stock G2's boot area, for tests only (never HP's bytes):
//! four FCB copies with HP's documented field values (written as HP's writer leaves them: the
//! FCB layout, then 0x00), a DBBT, and two boot images with HP's documented headers (IVT at
//! 0x400, loads at 0x80000000, entry 0x80002000, a DCD) whose content is a pattern, or, for the
//! loader's QEMU test, a stand-in program at the entry (`firmware/src/fake_hp.rs`).

use std::fs;
use std::path::Path;

use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_layout::geometry::{encode_page, Geometry};
use prisme_g2_layout::structs::{Fcb, FCB_FINGERPRINT};

use crate::fcb::FCB_LAYOUT_BYTES;
use crate::images::{DATA, PPB, RAW};

/// What to put on the chip.
#[derive(Debug, Clone)]
pub struct Opts {
    pub blocks: u32,
    /// Pages of HP's firmware 1 and 2.
    pub fw1_pages: u32,
    pub fw2_pages: u32,
    /// Block 13 bad (listed in the DBBT, its first pages 0x00): firmware 1 crosses it.
    pub bad_block_in_fw1: bool,
    /// Firmware 1's DCD writes a register the loader refuses (the SRC).
    pub bad_dcd_fw1: bool,
    /// Firmware 2's DCD too.
    pub bad_dcd_fw2: bool,
    /// Code placed at the entry (image offset 0x2000).
    pub code: Option<Vec<u8>>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            blocks: 80,
            fw1_pages: 70,
            fw2_pages: 6,
            bad_block_in_fw1: true,
            bad_dcd_fw1: false,
            bad_dcd_fw2: false,
            code: None,
        }
    }
}

/// The FCB copies' fields (HP's documented values; firmware sizes from `opts`).
pub fn fcb_payload(fw1_pages: u32, fw2_pages: u32) -> Vec<u8> {
    let mut b = vec![0u8; 1024];
    let mut put = |i: usize, v: u32| b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    put(1, FCB_FINGERPRINT);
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
    put(28, fw1_pages);
    put(29, fw2_pages);
    put(30, 256);
    put(31, 1992);
    put(32, 4);
    put(33, 2048);
    put(44, 34);
    b[12..16].copy_from_slice(&[80, 60, 25, 6]);
    let c = Fcb::expected_checksum(&b);
    b[0..4].copy_from_slice(&c.to_le_bytes());
    b
}

fn hp_geometry() -> Geometry {
    Geometry { meta: 36, data0: 512, datan: 512, ecc0: 4, eccn: 4, nblocks: 3, gf: 13, bbm_swap: Some((1992, 4)) }
}

/// A DCD of HP's format: writes CCM_CCGR0..2 (their reset value), checks CCGR0's low bits set,
/// a NOP; `bad`: also a write to SRC_GPR10 (outside the loader's rules).
pub fn dcd(bad: bool) -> Vec<u8> {
    let mut cmds: Vec<(u8, u8, Vec<u32>)> = vec![
        (0xCC, 4, vec![0x020C_4068, 0xffff_ffff, 0x020C_406C, 0xffff_ffff, 0x020C_4070, 0xffff_ffff]),
        (0xCF, 4 | 0x10, vec![0x020C_4068, 0x3, 100]),
        (0xC0, 0, vec![]),
    ];
    if bad {
        cmds.push((0xCC, 4, vec![0x020D_8044, 0x4000_0000]));
    }
    let mut b = vec![0xD2, 0, 0, 0x41];
    for (tag, param, words) in cmds {
        let len = 4 + 4 * words.len();
        b.extend_from_slice(&[tag, (len >> 8) as u8, len as u8, param]);
        for w in words {
            b.extend_from_slice(&w.to_be_bytes());
        }
    }
    let n = b.len();
    b[1] = (n >> 8) as u8;
    b[2] = n as u8;
    b
}

/// A boot image of `pages` pages (its length 1000 bytes short of them): HP's header layout,
/// `code` at 0x2000, a pattern elsewhere.
pub fn image(pages: u32, dcd: &[u8], code: Option<&[u8]>, seed: u8) -> Vec<u8> {
    let len = pages as usize * DATA - 1000;
    let mut b: Vec<u8> = (0..len).map(|i| ((i * 7) as u8).wrapping_add(seed) ^ (i >> 9) as u8).collect();
    b[..0x400].fill(0);
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    b[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x41]);
    put(&mut b, 0x404, 0x8000_2000);
    put(&mut b, 0x408, 0);
    put(&mut b, 0x40c, 0x8000_0440);
    put(&mut b, 0x410, 0x8000_0420);
    put(&mut b, 0x414, 0x8000_0400);
    put(&mut b, 0x418, 0);
    put(&mut b, 0x41c, 0);
    put(&mut b, 0x420, 0x8000_0000);
    put(&mut b, 0x424, len as u32);
    put(&mut b, 0x428, 0);
    b[0x440..0x440 + dcd.len()].copy_from_slice(dcd);
    if let Some(c) = code {
        b[0x2000..0x2000 + c.len()].copy_from_slice(c);
    }
    b
}

/// The fake HP's checksum of an image (`firmware/src/fake_hp.rs`).
pub fn fake_hp_sum(img: &[u8]) -> u32 {
    img.iter().fold(0u32, |s, b| s.wrapping_mul(31).wrapping_add(u32::from(*b)))
}

/// What [`make`] built.
pub struct Chip {
    pub raw: Vec<u8>,
    pub fw1: Vec<u8>,
    pub fw2: Vec<u8>,
    pub bad: Vec<u32>,
}

/// Builds the chip.
pub fn make(o: &Opts) -> Chip {
    let g = hp_geometry();
    let codes = g.codes().expect("BCH4");
    let mut raw = vec![0xFFu8; o.blocks as usize * PPB * RAW];
    let put_page = |raw: &mut Vec<u8>, page: u32, bytes: &[u8]| {
        let at = page as usize * RAW;
        raw[at..at + RAW].copy_from_slice(bytes);
    };
    // FCB copies: as HP's writer leaves them.
    let fg = Geometry::fcb_imx6ul();
    let fc = fg.codes().expect("BCH40");
    let fcb = fcb_payload(o.fw1_pages, o.fw2_pages);
    let mut fcb_raw = encode_page(&fg, &fc, &[0u8; 32], &fcb, RAW);
    fcb_raw[FCB_LAYOUT_BYTES..].fill(0);
    for k in 0..4 {
        put_page(&mut raw, k * 64, &fcb_raw);
    }
    // DBBT (pages 256 and 260; copies at 320, 384, 448 too).
    let bad: Vec<u32> = if o.bad_block_in_fw1 { vec![13] } else { vec![] };
    let mut h = vec![0u8; DATA];
    h[4..8].copy_from_slice(&0x5442_4244u32.to_le_bytes());
    h[8..12].copy_from_slice(&0x0100_0000u32.to_le_bytes());
    h[12..16].copy_from_slice(&(bad.len() as u32).to_le_bytes());
    h[16..20].copy_from_slice(&u32::from(!bad.is_empty()).to_le_bytes());
    let mut l = vec![0u8; DATA];
    l[4..8].copy_from_slice(&(bad.len() as u32).to_le_bytes());
    for (i, b) in bad.iter().enumerate() {
        l[8 + 4 * i..12 + 4 * i].copy_from_slice(&b.to_le_bytes());
    }
    for k in 0..4 {
        put_page(&mut raw, 256 + 64 * k, &encode_page(&g, &codes, &[0xFF; 36], &h, RAW));
        put_page(&mut raw, 260 + 64 * k, &encode_page(&g, &codes, &[0xFF; 36], &l, RAW));
    }
    for b in &bad {
        put_page(&mut raw, b * 64, &[0u8; RAW]);
        put_page(&mut raw, b * 64 + 1, &[0u8; RAW]);
    }
    // The two images.
    let fw1 = image(o.fw1_pages, &dcd(o.bad_dcd_fw1), o.code.as_deref(), 1);
    let fw2 = image(o.fw2_pages, &dcd(o.bad_dcd_fw2), o.code.as_deref(), 2);
    for (start, img) in [(768u32, &fw1), (4736, &fw2)] {
        let mut p = start;
        for chunk in img.chunks(DATA) {
            while bad.contains(&(p / 64)) {
                p = (p / 64 + 1) * 64;
            }
            let mut page = chunk.to_vec();
            page.resize(DATA, 0);
            put_page(&mut raw, p, &encode_page(&g, &codes, &[0xFF; 36], &page, RAW));
            p += 1;
        }
    }
    Chip { raw, fw1, fw2, bad }
}

/// Writes a backup folder as `tools/g2/backup` would (the files the installer reads):
/// `nand-raw.bin`, `blocks.tsv` (both passes alike, blocks 0..3 and the bad ones called bad by
/// Linux, as on the stock chip), `SHA256SUMS`.
pub fn write_backup(dir: &Path, chip: &Chip) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("nand-raw.bin"), &chip.raw)?;
    let mut tsv = String::from("block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote\n");
    for (b, blk) in chip.raw.chunks(PPB * RAW).enumerate() {
        let h = hex(&sha256(blk));
        let bad = u8::from(b < 4 || chip.bad.contains(&(b as u32)));
        tsv.push_str(&format!("{b}\t{bad}\t0\t0\t{h}\t{h}\t\n"));
    }
    fs::write(dir.join("blocks.tsv"), &tsv)?;
    let sums = format!("{}  blocks.tsv\n{}  nand-raw.bin\n", hex(&sha256(tsv.as_bytes())), hex(&sha256(&chip.raw)));
    fs::write(dir.join("SHA256SUMS"), sums)
}
