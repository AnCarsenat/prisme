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

/// The boot menu's decoding of a clean page, about four times faster than [`decode`]'s on the
/// Cortex-A7 (2026-12-31: the menu's load of Pr1sme, ~14 000 pages, was CPU-bound): each block's
/// parity checked 32 data bits at a time (four 256-entry tables of the code's remainder, 8 KiB:
/// "slicing by 4"; [`decode`] uses one table, a byte at a time, which the first stage's size
/// needs), the stored parity read as one word, the payload gathered with one shift per byte.
/// When every block's parity matches and the page is not all ones, the result is [`decode`]'s
/// (`Status::Clean`, the same payload and metadata: the tests compare them); any other page goes
/// to [`decode`] itself, which corrects it or says why not.
pub struct Fast {
    /// `tab[k][i]`: the register's change when byte `i` enters 8·k bits below the top of a 32-bit
    /// window (left-aligned, as [`Bch`]'s).
    tab: [[u64; 256]; 4],
    /// The parity's length in bits, and its left-aligned mask.
    deg: usize,
    mask: u64,
}

impl Fast {
    /// All zero: [`Fast::fill`] before use (a `static` in the firmware's `.bss`).
    pub const EMPTY: Fast = Fast { tab: [[0; 256]; 4], deg: 0, mask: 0 };

    /// The tables for `bch`'s code.
    pub fn fill(&mut self, bch: &Bch) {
        let g = bch.generator_aligned();
        for (k, t) in self.tab.iter_mut().enumerate() {
            for (i, e) in t.iter_mut().enumerate() {
                let mut r = ((i as u64) << (8 * k)) << 32;
                for _ in 0..32 {
                    let top = r >> 63 == 1;
                    r <<= 1;
                    if top {
                        r ^= g;
                    }
                }
                *e = r;
            }
        }
        self.deg = bch.ecc_bits();
        self.mask = !0u64 << (64 - self.deg);
    }

    /// `data(x) · x^deg mod g(x)` for the bits `start .. start + len`, left-aligned, if `len` is
    /// a multiple of 32 and the bytes are there (else `None`: the caller takes [`decode`]).
    fn remainder(&self, buf: &[u8], start: usize, len: usize) -> Option<u64> {
        if len % 32 != 0 || self.deg == 0 {
            return None;
        }
        let k = start / 8;
        let s = (start % 8) as u32;
        let words = len / 32;
        let b = buf.get(k..k + 4 * words + usize::from(s != 0))?;
        let mut r = 0u64;
        for j in 0..words {
            let w = u32::from_le_bytes([b[4 * j], b[4 * j + 1], b[4 * j + 2], b[4 * j + 3]]);
            // The stream's 32 bits from `start + 32·j`, its first bit in bit 31 (as the byte
            // table's bit reversal).
            let v = if s == 0 { w } else { (w >> s) | (u32::from(b[4 * j + 4]) << (32 - s)) }.reverse_bits();
            let top = ((r >> 32) as u32) ^ v;
            r = (r << 32)
                ^ self.tab[3][(top >> 24) as usize]
                ^ self.tab[2][((top >> 16) & 0xff) as usize]
                ^ self.tab[1][((top >> 8) & 0xff) as usize]
                ^ self.tab[0][(top & 0xff) as usize];
        }
        Some(r)
    }

    /// The stored parity at bit `at`, left-aligned (as [`Bch::stored`] before its shift).
    fn stored(&self, buf: &[u8], at: usize) -> Option<u64> {
        let k = at / 8;
        let s = (at % 8) as u32;
        let b = buf.get(k..k + 8 + usize::from(s != 0))?;
        let mut x = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        if s != 0 {
            x = (x >> s) | (u64::from(b[8]) << (64 - s));
        }
        Some(x.reverse_bits() & self.mask)
    }

    /// Whether the block at `start` (`len` data bits, then its parity) is clean.
    pub fn clean(&self, buf: &[u8], start: usize, len: usize) -> bool {
        match (self.remainder(buf, start, len), self.stored(buf, start + len)) {
            (Some(r), Some(p)) => r == p,
            _ => false,
        }
    }

    /// [`decode`], faster for a clean page (the type's notes).
    pub fn decode(
        &self,
        l: &Layout,
        bch: &Bch,
        raw: &mut [u8; RAW],
        payload: &mut [u8; DATA],
        meta: &mut [u8; META_MAX],
    ) -> Status {
        let p = bch.ecc_bits();
        let mut pos = 0usize;
        let mut ok = self.deg == p;
        for k in 0..1 + l.nblocks {
            let len = if k == 0 { (l.meta + l.data0) * 8 } else { l.datan * 8 };
            ok = ok && self.clean(&raw[..], pos, len);
            pos += len + p;
        }
        // (All ones: decode says erased.)
        if !ok || (raw[0] == 0xff && zeros(&raw[..], 0, pos, 0) == 0) {
            return decode(l, bch, raw, payload, meta);
        }
        gather_fast(&raw[..], 0, &mut meta[..l.meta]);
        gather_fast(&raw[..], l.meta * 8, &mut payload[..l.data0]);
        let mut q = (l.meta + l.data0) * 8 + p;
        for i in 0..l.nblocks {
            let at = l.data0 + i * l.datan;
            gather_fast(&raw[..], q, &mut payload[at..at + l.datan]);
            q += l.datan * 8 + p;
        }
        if let Some((byte, sbit)) = l.swap {
            if l.meta > 0 && byte < DATA {
                swap_bbm(&mut payload[..], &mut meta[..l.meta], byte, sbit);
            }
        }
        Status::Clean
    }
}

/// [`gather`] with one shift per byte (the bytes `from_bit / 8 ..` and one more).
fn gather_fast(raw: &[u8], from_bit: usize, out: &mut [u8]) {
    let k = from_bit / 8;
    let s = (from_bit % 8) as u32;
    if s == 0 {
        out.copy_from_slice(&raw[k..k + out.len()]);
        return;
    }
    match raw.get(k..k + out.len() + 1) {
        Some(src) => {
            for (o, w) in out.iter_mut().zip(src.windows(2)) {
                *o = (w[0] >> s) | (w[1] << (8 - s));
            }
        }
        None => gather(raw, from_bit, out),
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

    /// The fast decode gives decode's result on every kind of page: clean (several patterns),
    /// with bit errors (decode corrects them), erased (with and without flipped bits), all zeros,
    /// uncorrectable, random bytes; its remainder and stored parity are the code's.
    #[test]
    fn the_fast_decode_is_decode() {
        let bch = Bch::new(4).unwrap();
        let mut fast = Box::new(Fast::EMPTY);
        fast.fill(&bch);
        let l = hp();
        let mut pages: Vec<Vec<u8>> = Vec::new();
        for seed in [1u8, 2, 7, 99, 200, 255] {
            let (raw0, ..) = page(seed);
            pages.push(raw0.clone());
            let mut e = raw0.clone();
            for b in [3usize, 600, 1200, 2104] {
                e[b] ^= 1 << (seed % 8);
            }
            pages.push(e);
            let mut u = raw0;
            for b in [600usize, 650, 700, 750, 800] {
                u[b] ^= 0x01;
            }
            pages.push(u);
        }
        pages.push(vec![0xff; RAW]);
        let mut e = vec![0xffu8; RAW];
        e[10] = 0xfe;
        pages.push(e);
        pages.push(vec![0; RAW]);
        let mut x = 0x1234_5678u32;
        pages.push(
            (0..RAW)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect(),
        );
        for (n, pg) in pages.iter().enumerate() {
            let mut a: [u8; RAW] = pg.clone().try_into().unwrap();
            let mut b = a;
            let (mut pa, mut pb) = ([0u8; DATA], [0u8; DATA]);
            let (mut ma, mut mb) = ([0u8; META_MAX], [0u8; META_MAX]);
            let sa = decode(&l, &bch, &mut a, &mut pa, &mut ma);
            let sb = fast.decode(&l, &bch, &mut b, &mut pb, &mut mb);
            assert_eq!(sa, sb, "page {n}");
            assert_eq!(pa, pb, "page {n}: payload");
            assert_eq!(ma, mb, "page {n}: metadata");
            assert_eq!(a, b, "page {n}: the raw page as decode leaves it");
        }
        // The remainder and the stored parity of every block, at both bit offsets.
        let (raw0, ..) = page(5);
        let p = bch.ecc_bits();
        let mut pos = 0;
        for k in 0..4 {
            let len = if k == 0 { 548 * 8 } else { 512 * 8 };
            assert_eq!(fast.remainder(&raw0, pos, len).unwrap() >> (64 - p), bch.remainder(&raw0, pos, len));
            assert_eq!(fast.stored(&raw0, pos + len).unwrap() >> (64 - p), bch.stored(&raw0, pos + len));
            assert!(fast.clean(&raw0, pos, len), "block {k}");
            pos += len + p;
        }
        assert_eq!(pos, l.bits());
        // Not a multiple of 32 bits, or past the buffer: not claimed clean (decode decides).
        assert!(fast.remainder(&raw0, 0, 8).is_none() && fast.stored(&raw0, RAW * 8 - 8).is_none());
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
