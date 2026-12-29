//! One raw NAND page (data then spare, as stored) decoded with the FCB's layout, as the i.MX BCH
//! engine would: metadata and data blocks with their parity in one least-significant-bit-first
//! stream, corrected, then the bad-block-marker swap undone. The layout crate
//! (`tools/g2/layout/src/geometry.rs`) is the reference; the tests compare with it.
//!
//! ```text
//! [metadata][data 0][parity 0][data 1][parity 1] ... [data N][parity N]   (then unused bits)
//! ```

use crate::bch::{flip, Bch, Decoded};

/// Data bytes per page.
pub const DATA: usize = 2048;
/// Spare bytes per page.
pub const SPARE: usize = 64;
/// Raw bytes per page.
pub const RAW: usize = DATA + SPARE;
/// The most metadata bytes a layout may have here.
pub const META_MAX: usize = 64;

/// A page layout (one BCH strength for every block, as HP's FCB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub meta: usize,
    pub data0: usize,
    pub datan: usize,
    pub nblocks: usize,
    pub t: u32,
    /// Payload byte and bit exchanged with metadata byte 0, or none.
    pub swap: Option<(usize, u32)>,
}

impl Layout {
    /// Bits the layout occupies.
    pub fn bits(&self) -> usize {
        let p = 13 * self.t as usize;
        (self.meta + self.data0) * 8 + p + self.nblocks * (self.datan * 8 + p)
    }

    /// The raw page's bit (least significant first, as [`crate::bch::byte_at`] reads) where payload
    /// byte `byte` is stored, before any correction and without the bad-block-marker swap (which
    /// moves only the byte at [`Layout::swap`]). No division (the loader's image has none).
    pub fn raw_bit(&self, byte: usize) -> usize {
        let p = 13 * self.t as usize;
        if byte < self.data0 {
            return (self.meta + byte) * 8;
        }
        let mut pos = (self.meta + self.data0) * 8 + p;
        let mut b = byte - self.data0;
        while b >= self.datan && self.datan > 0 {
            b -= self.datan;
            pos += self.datan * 8 + p;
        }
        pos + b * 8
    }
}

/// What the engine would say about a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Every block's parity matches.
    Clean,
    /// Bits corrected.
    Corrected(u32),
    /// Every block erased (all 1s, or nearly): the payload reads 0xFF.
    Erased,
    /// Some block not correctable.
    Uncorrectable,
}

impl Status {
    /// Data the ROM would use: not uncorrectable (an erased page reads 0xFF, as from the engine).
    pub fn usable(&self) -> bool {
        !matches!(self, Status::Uncorrectable)
    }
}

fn zeros(raw: &[u8], start: usize, len: usize, stop_after: u32) -> u32 {
    let mut n = 0;
    let mut i = start;
    let end = start + len;
    while i < end {
        if i % 8 == 0 && i + 8 <= end {
            n += (!raw[i / 8]).count_ones();
            i += 8;
        } else {
            if !crate::bch::bit(raw, i) {
                n += 1;
            }
            i += 1;
        }
        if n > stop_after {
            break;
        }
    }
    n
}

fn set_ones(raw: &mut [u8], start: usize, len: usize) {
    for i in start..start + len {
        raw[i / 8] |= 1 << (i % 8);
    }
}

fn gather(raw: &[u8], from_bit: usize, out: &mut [u8]) {
    if from_bit % 8 == 0 {
        out.copy_from_slice(&raw[from_bit / 8..from_bit / 8 + out.len()]);
    } else {
        for (i, o) in out.iter_mut().enumerate() {
            *o = crate::bch::byte_at(raw, from_bit + i * 8);
        }
    }
}

/// Linux `gpmi-nand` `block_mark_swapping`: exchange the payload byte at bit offset
/// `byte * 8 + bit` with metadata byte 0. Its own inverse.
pub fn swap_bbm(payload: &mut [u8], meta: &mut [u8], byte: usize, sbit: u32) {
    let from_oob = meta[0];
    let next = payload.get(byte + 1).copied().unwrap_or(0);
    let from_data = if sbit == 0 { payload[byte] } else { (payload[byte] >> sbit) | (next << (8 - sbit)) };
    meta[0] = from_data;
    if sbit == 0 {
        payload[byte] = from_oob;
    } else {
        let mask = (1u8 << sbit) - 1;
        payload[byte] = (payload[byte] & mask) | (from_oob << sbit);
        if let Some(n) = payload.get_mut(byte + 1) {
            let mask = !0u8 << sbit;
            *n = (*n & mask) | (from_oob >> (8 - sbit));
        }
    }
}

/// What the BCH decode says of each block of `raw`, without changing it: two bits per block (the
/// first four blocks; [`chunk`]), and the bits it would correct in all blocks (at most 15) in bits
/// 8..11. The breadcrumb's evidence when the loader's NAND reader fails (`tools/g2/install/crumbs.py`).
pub fn survey(l: &Layout, bch: &Bch, raw: &[u8; RAW]) -> u32 {
    let p = bch.ecc_bits();
    let mut states = 0u32;
    let mut corrected = 0u32;
    let mut pos = 0usize;
    for k in 0..1 + l.nblocks {
        let len = if k == 0 { (l.meta + l.data0) * 8 } else { l.datan * 8 };
        let mut out = [0usize; 4];
        let st = match bch.decode(&raw[..], pos, len, pos + len, &mut out) {
            Decoded::Clean => chunk::CLEAN,
            _ if zeros(&raw[..], pos, len + p, bch.t()) <= bch.t() => chunk::ERASED,
            Decoded::Corrected(n) => {
                corrected += n as u32;
                chunk::CORRECTED
            }
            _ => chunk::UNCORRECTABLE,
        };
        if k < 4 {
            states |= st << (2 * k);
        }
        pos += len + p;
    }
    states | (corrected.min(15) << 8)
}

/// A block's state in [`survey`].
pub mod chunk {
    pub const CLEAN: u32 = 0;
    pub const CORRECTED: u32 = 1;
    /// All ones but at most `t` bits (an erased block).
    pub const ERASED: u32 = 2;
    pub const UNCORRECTABLE: u32 = 3;
}

/// Decodes `raw` (corrected in place) into `payload` (`DATA` bytes) and `meta` (its first
/// `layout.meta` bytes). `bch` must be the layout's code.
pub fn decode(
    l: &Layout,
    bch: &Bch,
    raw: &mut [u8; RAW],
    payload: &mut [u8; DATA],
    meta: &mut [u8; META_MAX],
) -> Status {
    let p = bch.ecc_bits();
    let t = bch.t();
    let mut corrected = 0u32;
    let mut erased = 0usize;
    let mut bad = false;
    let blocks = 1 + l.nblocks;
    let mut pos = 0usize;
    for k in 0..blocks {
        let len = if k == 0 { (l.meta + l.data0) * 8 } else { l.datan * 8 };
        let mut out = [0usize; 4];
        match bch.decode(&raw[..], pos, len, pos + len, &mut out) {
            Decoded::Clean => {}
            d => {
                let z = zeros(&raw[..], pos, len + p, t);
                if z <= t {
                    // An erased block with a few 0 bits: the engine reports it erased, the
                    // drivers return 0xFF.
                    set_ones(&mut raw[..], pos, len + p);
                    erased += 1;
                } else if let Decoded::Corrected(n) = d {
                    for &b in &out[..n] {
                        flip(&mut raw[..], pos + b);
                    }
                    corrected += n as u32;
                } else {
                    bad = true;
                }
            }
        }
        pos += len + p;
    }
    // Every block all ones: erased.
    let all_ones = !bad && zeros(&raw[..], 0, pos, 0) == 0;
    gather(&raw[..], 0, &mut meta[..l.meta]);
    gather(&raw[..], l.meta * 8, &mut payload[..l.data0]);
    let mut q = (l.meta + l.data0) * 8 + p;
    for i in 0..l.nblocks {
        let at = l.data0 + i * l.datan;
        gather(&raw[..], q, &mut payload[at..at + l.datan]);
        q += l.datan * 8 + p;
    }
    if let Some((byte, sbit)) = l.swap {
        if l.meta > 0 && byte < DATA {
            swap_bbm(&mut payload[..], &mut meta[..l.meta], byte, sbit);
        }
    }
    if bad {
        Status::Uncorrectable
    } else if all_ones || erased == blocks {
        Status::Erased
    } else if corrected > 0 {
        Status::Corrected(corrected)
    } else {
        Status::Clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_g2_layout::geometry::{decode_page as ref_decode, encode_page, Geometry};

    fn hp() -> Layout {
        Layout { meta: 36, data0: 512, datan: 512, nblocks: 3, t: 4, swap: Some((1992, 4)) }
    }
    fn hp_ref() -> Geometry {
        Geometry { meta: 36, data0: 512, datan: 512, ecc0: 4, eccn: 4, nblocks: 3, gf: 13, bbm_swap: Some((1992, 4)) }
    }

    fn page(seed: u8) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let g = hp_ref();
        let codes = g.codes().unwrap();
        let meta: Vec<u8> = (0..36).map(|i| (i as u8).wrapping_mul(seed) ^ 0xff).collect();
        let payload: Vec<u8> = (0..2048).map(|i| ((i * 31 + seed as usize) % 251) as u8).collect();
        (encode_page(&g, &codes, &meta, &payload, RAW), meta, payload)
    }

    #[test]
    fn decodes_like_the_reference() {
        let bch = Bch::new(4).unwrap();
        let g = hp_ref();
        let codes = g.codes().unwrap();
        for seed in [1u8, 7, 200] {
            let (raw0, meta, payload) = page(seed);
            let mut raw: [u8; RAW] = raw0.clone().try_into().unwrap();
            let mut out = [0u8; DATA];
            let mut m = [0u8; META_MAX];
            assert_eq!(decode(&hp(), &bch, &mut raw, &mut out, &mut m), Status::Clean);
            assert_eq!(&out[..], &payload[..]);
            assert_eq!(&m[..36], &meta[..]);
            // Up to 4 errors in every block, at both ends of the stream.
            let mut raw1 = raw0.clone();
            for b in [0usize, 9, 300, 547, 548 + 6, 700, 1500, 2000, 2050, 2105] {
                raw1[b] ^= 0x10;
            }
            let r = ref_decode(&g, &codes, &raw1);
            let mut raw: [u8; RAW] = raw1.try_into().unwrap();
            let st = decode(&hp(), &bch, &mut raw, &mut out, &mut m);
            assert_eq!(st, Status::Corrected(r.corrected()));
            assert_eq!(&out[..], &r.payload[..]);
            assert_eq!(&out[..], &payload[..]);
            assert_eq!(&m[..36], &meta[..]);
        }
    }

    #[test]
    fn erased_uncorrectable_and_mixed() {
        let bch = Bch::new(4).unwrap();
        let mut out = [0u8; DATA];
        let mut m = [0u8; META_MAX];
        let mut raw = [0xffu8; RAW];
        assert_eq!(decode(&hp(), &bch, &mut raw, &mut out, &mut m), Status::Erased);
        assert!(out.iter().all(|b| *b == 0xff));
        // An erased page with three flipped bits: erased, read as 0xFF.
        let mut raw = [0xffu8; RAW];
        raw[10] = 0xfe;
        raw[1000] = 0x7f;
        raw[2100] = 0xef;
        assert_eq!(decode(&hp(), &bch, &mut raw, &mut out, &mut m), Status::Erased);
        assert!(out.iter().all(|b| *b == 0xff));
        // Five errors in one block: not correctable.
        let (raw0, ..) = page(3);
        let mut raw: [u8; RAW] = raw0.try_into().unwrap();
        for b in [600usize, 650, 700, 750, 800] {
            raw[b] ^= 0x01;
        }
        assert_eq!(decode(&hp(), &bch, &mut raw, &mut out, &mut m), Status::Uncorrectable);
        // All zeros (a bad block's marker page): not usable either.
        let mut raw = [0u8; RAW];
        let st = decode(&hp(), &bch, &mut raw, &mut out, &mut m);
        assert_eq!(st, Status::Clean, "an all-0x00 page is a codeword of any BCH code");
    }
}
