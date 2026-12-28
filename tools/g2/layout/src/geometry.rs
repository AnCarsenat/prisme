//! The i.MX BCH engine's page layout, and decoding one raw page with it.
//!
//! A raw page, as the engine writes it (i.MX6ULL reference manual, BCH chapter; Linux
//! `gpmi-nand`, U-Boot `mxs_nand`), is one bit stream, least significant bit of each byte
//! first:
//!
//! ```text
//! [metadata][data 0][parity 0][data 1][parity 1] ... [data N][parity N]   (then unused bits)
//! ```
//!
//! Block 0 covers the metadata and data 0 (when data 0 is empty, block 0 is the metadata
//! alone). Parity blocks are `m * t` bits and need not end on a byte boundary. With
//! bad-block-marker swapping on (the FCB's `DISBBM` = 0), the payload byte at bit offset
//! `BadBlockMarkerByte * 8 + BadBlockMarkerStartBit` is exchanged with metadata byte 0 after
//! correction, so that the physical byte at the start of the spare area keeps the factory
//! marker's place.

use crate::bch::{bit, flip_bit, Bch, BchError, Decoded};

/// A BCH page layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geometry {
    /// Metadata bytes at the start of the page.
    pub meta: usize,
    /// Data bytes in block 0 (may be 0).
    pub data0: usize,
    /// Data bytes in each further block.
    pub datan: usize,
    /// Correctable bits of block 0.
    pub ecc0: u32,
    /// Correctable bits of the further blocks.
    pub eccn: u32,
    /// Further blocks after block 0 (the engine's `NBLOCKS`, the FCB's `NumEccBlocksPerPage`).
    pub nblocks: usize,
    /// Galois field: 13 or 14.
    pub gf: u32,
    /// Bad-block-marker swap: payload byte offset and start bit, or none.
    pub bbm_swap: Option<(usize, u32)>,
}

impl Geometry {
    /// The layout the boot ROM reads the FCB with on the i.MX6UL/6ULL: 32 bytes of metadata,
    /// eight 128-byte blocks with 40-bit BCH over GF(2^13), no randomizer, no swap (U-Boot
    /// `mxs_nand_mode_fcb_40bit`, `cmd_nandbcb.c` `imx6ul_plat_config`).
    pub fn fcb_imx6ul() -> Geometry {
        Geometry { meta: 32, data0: 128, datan: 128, ecc0: 40, eccn: 40, nblocks: 7, gf: 13, bbm_swap: None }
    }

    /// Payload bytes per page (metadata excluded).
    pub fn payload(&self) -> usize {
        self.data0 + self.nblocks * self.datan
    }

    /// Bits the layout occupies on the page.
    pub fn bits(&self) -> usize {
        let b0 = (self.meta + self.data0) * 8 + (self.gf * self.ecc0) as usize;
        let bn = self.datan * 8 + (self.gf * self.eccn) as usize;
        b0 + self.nblocks * bn
    }

    /// Bytes the layout occupies on the page, rounded up.
    pub fn bytes(&self) -> usize {
        self.bits().div_ceil(8)
    }

    /// Where Linux's `gpmi-nand` (and U-Boot's `mxs_nand`) put the bad-block-marker swap for
    /// this layout on a page of `page_data` bytes: the payload bit that lands on the physical
    /// first spare byte. Only meaningful when every further block has the same parity size.
    pub fn bbm_position(&self, page_data: usize) -> Option<(usize, u32)> {
        let before = (self.gf * self.eccn) as usize * self.nblocks + self.meta * 8;
        let bits = (page_data * 8).checked_sub(before)?;
        Some((bits / 8, (bits % 8) as u32))
    }

    /// The codes for block 0 and the further blocks.
    pub fn codes(&self) -> Result<Codes, BchError> {
        let c0 = if self.ecc0 == 0 { None } else { Some(Bch::new(self.gf, self.ecc0)?) };
        let same = self.eccn == self.ecc0 && self.nblocks > 0;
        let cn = if self.eccn == 0 || self.nblocks == 0 || same { None } else { Some(Bch::new(self.gf, self.eccn)?) };
        Ok(Codes { c0, cn, same })
    }
}

/// The BCH codes of a layout (block 0, further blocks).
pub struct Codes {
    c0: Option<Bch>,
    cn: Option<Bch>,
    /// The further blocks use block 0's code.
    same: bool,
}

impl Codes {
    fn zero(&self) -> Option<&Bch> {
        self.c0.as_ref()
    }
    fn n(&self) -> Option<&Bch> {
        if self.same {
            self.c0.as_ref()
        } else {
            self.cn.as_ref()
        }
    }
}

/// What the engine would say about one block of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkStatus {
    /// Every bit of the block (data and parity) reads 1, or nearly: an erased block. The value
    /// is the number of 0 bits (at most t).
    Erased(u32),
    /// The parity matches.
    Clean,
    /// Corrected this many bits.
    Corrected(u32),
    /// Not correctable with this layout.
    Uncorrectable,
}

/// One decoded page.
#[derive(Debug, Clone)]
pub struct PageDecode {
    pub chunks: Vec<ChunkStatus>,
    /// Metadata, after correction and the swap.
    pub meta: Vec<u8>,
    /// Payload, after correction and the swap.
    pub payload: Vec<u8>,
}

impl PageDecode {
    /// Every block erased.
    pub fn erased(&self) -> bool {
        self.chunks.iter().all(|c| matches!(c, ChunkStatus::Erased(_)))
    }
    /// Some block not correctable.
    pub fn uncorrectable(&self) -> bool {
        self.chunks.contains(&ChunkStatus::Uncorrectable)
    }
    /// Bits corrected (erased blocks' 0 bits included).
    pub fn corrected(&self) -> u32 {
        self.chunks
            .iter()
            .map(|c| match c {
                ChunkStatus::Erased(n) | ChunkStatus::Corrected(n) => *n,
                _ => 0,
            })
            .sum()
    }
    /// Data usable: nothing uncorrectable and not erased.
    pub fn good(&self) -> bool {
        !self.uncorrectable() && !self.erased()
    }
}

fn zeros(raw: &[u8], start: usize, len: usize, stop_after: u32) -> u32 {
    let mut n = 0;
    for i in 0..len {
        if !bit(raw, start + i) {
            n += 1;
            if n > stop_after {
                break;
            }
        }
    }
    n
}

/// Decodes one raw page (data then spare, as stored) with a layout.
pub fn decode_page(g: &Geometry, codes: &Codes, raw: &[u8]) -> PageDecode {
    let mut work = raw.to_vec();
    if work.len() * 8 < g.bits() {
        work.resize(g.bytes(), 0xff);
    }
    let mut chunks = Vec::with_capacity(1 + g.nblocks);
    // (start bit, data bits, code) per block; block 0 includes the metadata.
    let mut spans: Vec<(usize, usize, Option<&Bch>, u32)> = Vec::new();
    let mut pos = 0usize;
    let b0 = (g.meta + g.data0) * 8;
    spans.push((pos, b0, codes.zero(), g.ecc0));
    pos += b0 + (g.gf * g.ecc0) as usize;
    for _ in 0..g.nblocks {
        let bn = g.datan * 8;
        spans.push((pos, bn, codes.n(), g.eccn));
        pos += bn + (g.gf * g.eccn) as usize;
    }
    for (start, len, code, t) in spans {
        let ecc_bits = (g.gf * t) as usize;
        let z = zeros(&work, start, len + ecc_bits, t);
        let status = match code {
            // Every bit 1: erased, whatever the code says (fast path).
            Some(_) if z == 0 => ChunkStatus::Erased(0),
            None => ChunkStatus::Clean,
            Some(code) => match code.decode(&work, start, len, start + len) {
                Decoded::Clean => {
                    if z == 0 {
                        ChunkStatus::Erased(0)
                    } else {
                        ChunkStatus::Clean
                    }
                }
                // An erased block with a few 0 bits: what the engine (erase threshold) and
                // the drivers report as erased with bit flips.
                _ if z <= t => ChunkStatus::Erased(z),
                Decoded::Corrected(bits) => {
                    for b in &bits {
                        flip_bit(&mut work, start + b);
                    }
                    ChunkStatus::Corrected(bits.len() as u32)
                }
                Decoded::Uncorrectable => ChunkStatus::Uncorrectable,
            },
        };
        chunks.push(status);
    }
    // Gather metadata and payload bytes from the (corrected) stream.
    let get = |from_bit: usize, n: usize| -> Vec<u8> {
        let mut out = vec![0u8; n];
        for (i, o) in out.iter_mut().enumerate() {
            let mut v = 0u8;
            for k in 0..8 {
                if bit(&work, from_bit + i * 8 + k) {
                    v |= 1 << k;
                }
            }
            *o = v;
        }
        out
    };
    let mut meta = get(0, g.meta);
    let mut payload = get(g.meta * 8, g.data0);
    let mut p = b0 + (g.gf * g.ecc0) as usize;
    for _ in 0..g.nblocks {
        payload.extend(get(p, g.datan));
        p += g.datan * 8 + (g.gf * g.eccn) as usize;
    }
    if let Some((byte, sbit)) = g.bbm_swap {
        if !meta.is_empty() && byte < payload.len() {
            swap_bbm(&mut payload, &mut meta, byte, sbit);
        }
    }
    PageDecode { chunks, meta, payload }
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

/// Builds a raw page from metadata and payload with a layout (the swap applied, parity
/// computed); the rest of the page is 0xFF. It builds bytes in memory and never reaches a
/// device: synthetic test images, and the phase-4 installer's FCB and loader pages
/// (`tools/g2/install`), which are checked by decoding them again with [`decode_page`].
pub fn encode_page(g: &Geometry, codes: &Codes, meta: &[u8], payload: &[u8], page_bytes: usize) -> Vec<u8> {
    use crate::bch::set_bit;
    let mut meta = meta.to_vec();
    let mut payload = payload.to_vec();
    if let Some((byte, sbit)) = g.bbm_swap {
        swap_bbm(&mut payload, &mut meta, byte, sbit);
    }
    let mut raw = vec![0xffu8; page_bytes.max(g.bytes())];
    let put = |raw: &mut [u8], at: usize, bytes: &[u8]| {
        for (i, b) in bytes.iter().enumerate() {
            for k in 0..8 {
                set_bit(raw, at + i * 8 + k, (b >> k) & 1 == 1);
            }
        }
    };
    put(&mut raw, 0, &meta);
    put(&mut raw, g.meta * 8, &payload[..g.data0]);
    let b0 = (g.meta + g.data0) * 8;
    if let Some(c) = codes.zero() {
        c.encode(&mut raw, 0, b0, b0);
    }
    let mut p = b0 + (g.gf * g.ecc0) as usize;
    for i in 0..g.nblocks {
        let from = g.data0 + i * g.datan;
        put(&mut raw, p, &payload[from..from + g.datan]);
        if let Some(c) = codes.n() {
            c.encode(&mut raw, p, g.datan * 8, p + g.datan * 8);
        }
        p += g.datan * 8 + (g.gf * g.eccn) as usize;
    }
    raw.truncate(page_bytes);
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linux_g2() -> Geometry {
        // Linux's choice for a 2048+64 chip with 8-bit, 512-byte ECC (the backup's manifest).
        let mut g = Geometry { meta: 10, data0: 512, datan: 512, ecc0: 8, eccn: 8, nblocks: 3, gf: 13, bbm_swap: None };
        g.bbm_swap = g.bbm_position(2048);
        g
    }

    #[test]
    fn fcb_layout_size_matches_u_boot() {
        // mxs_nand_mode_fcb_40bit: 1024 data + 552 = 1576 bytes.
        assert_eq!(Geometry::fcb_imx6ul().bits(), 1576 * 8);
        assert_eq!(Geometry::fcb_imx6ul().payload(), 1024);
    }

    #[test]
    fn linux_bbm_position() {
        // 2048 * 8 - (8 * 13 * 3 + 10 * 8) = 15992 = byte 1999, bit 0.
        assert_eq!(linux_g2().bbm_position(2048), Some((1999, 0)));
        let bch4 = Geometry { meta: 36, ecc0: 4, eccn: 4, ..linux_g2() };
        // 2048 * 8 - (4 * 13 * 3 + 36 * 8) = 15940 = byte 1992, bit 4.
        assert_eq!(bch4.bbm_position(2048), Some((1992, 4)));
    }

    #[test]
    fn round_trip_with_swap_and_errors() {
        for g in [
            linux_g2(),
            Geometry { meta: 36, ecc0: 4, eccn: 4, bbm_swap: Some((1992, 4)), ..linux_g2() },
            Geometry::fcb_imx6ul(),
        ] {
            let codes = g.codes().unwrap();
            let meta: Vec<u8> = (0..g.meta).map(|i| i as u8 ^ 0x5a).collect();
            let payload: Vec<u8> = (0..g.payload()).map(|i| (i * 31 % 251) as u8).collect();
            let mut raw = encode_page(&g, &codes, &meta, &payload, 2112);
            if g.bbm_swap.is_some() {
                // The physical first spare byte holds metadata byte 0, as a good block's
                // marker would be kept by the swap.
                assert_eq!(raw[2048], meta[0]);
            }
            let d = decode_page(&g, &codes, &raw);
            assert!(d.chunks.iter().all(|c| *c == ChunkStatus::Clean), "{:?}", d.chunks);
            assert_eq!(d.meta, meta);
            assert_eq!(d.payload, payload);
            raw[100] ^= 0x01;
            raw[700] ^= 0x80;
            let d = decode_page(&g, &codes, &raw);
            assert_eq!(d.corrected(), 2);
            assert_eq!(d.payload, payload);
        }
    }

    #[test]
    fn erased_and_mismatched_layouts() {
        let g = linux_g2();
        let codes = g.codes().unwrap();
        let mut raw = vec![0xffu8; 2112];
        let d = decode_page(&g, &codes, &raw);
        assert!(d.erased());
        raw[3] = 0xfe;
        assert_eq!(decode_page(&g, &codes, &raw).chunks[0], ChunkStatus::Erased(1));
        // A page written with BCH4 / 36-byte metadata, read with Linux's BCH8 / 10 bytes:
        // not correctable (the backup's "not correctable" count).
        let hp_like = Geometry { meta: 36, ecc0: 4, eccn: 4, bbm_swap: Some((1992, 4)), ..linux_g2() };
        let hc = hp_like.codes().unwrap();
        let payload: Vec<u8> = (0..2048).map(|i| (i * 7 % 256) as u8).collect();
        let raw = encode_page(&hp_like, &hc, &[0xff; 36], &payload, 2112);
        assert!(decode_page(&g, &codes, &raw).uncorrectable());
        assert!(decode_page(&hp_like, &hc, &raw).good());
    }
}
