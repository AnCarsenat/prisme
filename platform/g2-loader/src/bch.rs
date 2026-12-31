//! Binary BCH over GF(2^13), t ≤ 4, as the i.MX BCH engine writes it: the same conventions as
//! the layout crate's codec (`tools/g2/layout/src/bch.rs`, checked against kobs and U-Boot):
//! a chunk is a stream of bits, **least significant bit of each byte first**; the first data bit
//! is the highest-degree coefficient; the parity is `data(x) · x^(13·t) mod g(x)`, its
//! highest-degree coefficient first; Linux's primitive polynomial `0x201b`.
//!
//! Small and table-light for the on-chip RAM: the parity check (every chunk of every page) is a
//! byte-at-a-time CRC with one 256-entry table; the full decode (syndromes, Berlekamp–Massey,
//! Chien search) runs only for a chunk whose parity does not match, with a bitwise GF multiply.
//! `t ≤ 4` keeps the remainder in one `u64` (13·4 = 52 bits): HP's boot images use BCH4.

/// Field: GF(2^13).
pub const M: u32 = 13;
/// Multiplicative group order, 2^13 − 1.
pub const N: usize = 8191;
/// Linux `lib/bch.c`'s primitive polynomial for m = 13.
pub const PRIM: u16 = 0x201b;
/// The strongest code supported (the remainder must fit 64 bits).
pub const T_MAX: u32 = 4;

/// Bit `i` of a least-significant-bit-first stream.
#[inline]
pub fn bit(buf: &[u8], i: usize) -> bool {
    (buf[i / 8] >> (i % 8)) & 1 == 1
}

/// Flips bit `i` of a stream.
#[inline]
pub fn flip(buf: &mut [u8], i: usize) {
    buf[i / 8] ^= 1 << (i % 8);
}

/// The byte made of stream bits `i .. i + 8` (bit `i` is its least significant bit).
#[inline]
pub fn byte_at(buf: &[u8], i: usize) -> u8 {
    let s = i % 8;
    let k = i / 8;
    if s == 0 {
        buf[k]
    } else {
        (buf[k] >> s) | (buf[k + 1] << (8 - s))
    }
}

/// Multiplication in GF(2^13), bit by bit (no tables).
pub fn gf_mul(mut a: u16, mut b: u16) -> u16 {
    let mut r: u16 = 0;
    while b != 0 {
        if b & 1 != 0 {
            r ^= a;
        }
        b >>= 1;
        a <<= 1;
        if a & (1 << M) != 0 {
            a ^= PRIM;
        }
    }
    r
}

/// `e mod N` without a division (`N` = 2^13 - 1: fold the high bits onto the low ones), which
/// keeps a division routine out of the loader's image.
fn mod_n(mut e: usize) -> usize {
    while e > N {
        e = (e & N) + (e >> M);
    }
    if e == N {
        0
    } else {
        e
    }
}

/// `a^e` in GF(2^13).
pub fn gf_pow(a: u16, e: usize) -> u16 {
    let mut base = a;
    let mut r: u16 = 1;
    let mut e = mod_n(e);
    while e != 0 {
        if e & 1 != 0 {
            r = gf_mul(r, base);
        }
        base = gf_mul(base, base);
        e >>= 1;
    }
    r
}

/// `a / b` (b ≠ 0).
pub fn gf_div(a: u16, b: u16) -> u16 {
    gf_mul(a, gf_pow(b, N - 1))
}

/// The primitive element α (the polynomial x).
pub const ALPHA: u16 = 2;

/// The result of checking one chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoded {
    /// The parity matches.
    Clean,
    /// This many errors located (their stream indices are in the output array).
    Corrected(usize),
    /// Not correctable.
    Uncorrectable,
}

/// A BCH code, t ≤ 4, over GF(2^13).
///
/// The parity register is kept **left-aligned** in its `u64` (the coefficient of x^(deg-1) in
/// bit 63): every shift of it is then by a constant, and the first stage carries no 64-bit
/// shift routine (`__aeabi_llsl`/`llsr`, install-design §9.9: its 9 pages).
#[derive(Clone)]
pub struct Bch {
    t: u32,
    deg: u32,
    /// g(x) without its x^deg term, left-aligned (the coefficient of x^(deg-1) in bit 63).
    gen_al: u64,
    /// CRC table: the remainder of `i · x^deg` for every byte `i`, left-aligned.
    table: [u64; 256],
}

impl core::fmt::Debug for Bch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Bch(t={})", self.t)
    }
}

/// Carry-less product of two binary polynomials (degrees summing below 64).
fn clmul(a: u64, b: u64) -> u64 {
    let mut r = 0u64;
    let mut a = a;
    let mut b = b;
    while b != 0 {
        if b & 1 != 0 {
            r ^= a;
        }
        b >>= 1;
        a <<= 1;
    }
    r
}

impl Bch {
    /// The code correcting `t` errors (1 ≤ t ≤ [`T_MAX`]).
    pub fn new(t: u32) -> Option<Bch> {
        if t == 0 || t > T_MAX {
            return None;
        }
        // g(x) = product of the minimal polynomials of α^1 .. α^(2t) (one per cyclotomic coset).
        let mut seen = [false; 2 * T_MAX as usize + 1];
        let mut g: u64 = 1;
        for i in 1..2 * t as usize + 1 {
            if seen[i] {
                continue;
            }
            // The coset of i: i, 2i, 4i, ... (mod N); mark its members up to 2t.
            let mut coeffs = [0u16; M as usize + 2];
            coeffs[0] = 1;
            let mut len = 1usize;
            let mut j = i;
            loop {
                if j <= 2 * t as usize {
                    seen[j] = true;
                }
                // Multiply the polynomial by (x + α^j).
                let r = gf_pow(ALPHA, j);
                let mut next = [0u16; M as usize + 2];
                for k in 0..len {
                    next[k + 1] ^= coeffs[k];
                    next[k] ^= gf_mul(coeffs[k], r);
                }
                coeffs = next;
                len += 1;
                j = mod_n(j * 2);
                if j == i || len > M as usize + 1 {
                    break;
                }
            }
            // (Highest coefficient first: shifts by one only.)
            let mut mp = 0u64;
            for c in coeffs[..len].iter().rev() {
                match c {
                    0 | 1 => mp = (mp << 1) | u64::from(*c),
                    _ => return None,
                }
            }
            g = clmul(g, mp);
        }
        let deg = 63 - g.leading_zeros();
        if deg != M * t {
            return None;
        }
        // g's x^deg term to bit 63, then shifted out: g(x) - x^deg, left-aligned.
        let mut ga = g;
        while ga >> 63 == 0 {
            ga <<= 1;
        }
        let gen_al = ga << 1;
        let mut table = [0u64; 256];
        for (i, e) in table.iter_mut().enumerate() {
            let mut r = (i as u64) << 56;
            for _ in 0..8 {
                let top = r >> 63 == 1;
                r <<= 1;
                if top {
                    r ^= gen_al;
                }
            }
            *e = r;
        }
        Some(Bch { t, deg, gen_al, table })
    }

    /// Correctable errors per chunk.
    pub fn t(&self) -> u32 {
        self.t
    }

    /// Parity bits per chunk (13·t).
    pub fn ecc_bits(&self) -> usize {
        self.deg as usize
    }

    /// g(x) without its x^deg term, left-aligned (the coefficient of x^(deg-1) in bit 63): for
    /// [`crate::page::Fast`]'s tables.
    pub fn generator_aligned(&self) -> u64 {
        self.gen_al
    }

    /// `data(x) · x^deg mod g(x)` for the data bits `start .. start + len` (`len` a multiple of
    /// 8; `start` any bit), as a polynomial (bit k = coefficient of x^k).
    pub fn remainder(&self, buf: &[u8], start: usize, len: usize) -> u64 {
        self.remainder_al(buf, start, len) >> (64 - self.deg)
    }

    /// [`Bch::remainder`], left-aligned.
    fn remainder_al(&self, buf: &[u8], start: usize, len: usize) -> u64 {
        let mut r: u64 = 0;
        let mut i = start;
        let end = start + len;
        while i + 8 <= end {
            // The stream's first bit is the byte's LSB; the register takes the highest degree
            // first, so the byte enters bit-reversed.
            let v = byte_at(buf, i).reverse_bits();
            let idx = ((r >> 56) as u8 ^ v) as usize;
            r = (r << 8) ^ self.table[idx];
            i += 8;
        }
        // A tail shorter than a byte (never with the G2's layouts): bit by bit.
        while i < end {
            let fb = (r >> 63 == 1) ^ bit(buf, i);
            r <<= 1;
            if fb {
                r ^= self.gen_al;
            }
            i += 1;
        }
        r
    }

    /// The stored parity at `ecc_start`, as a polynomial (bit k = coefficient of x^k).
    pub fn stored(&self, buf: &[u8], ecc_start: usize) -> u64 {
        self.stored_al(buf, ecc_start) >> (64 - self.deg)
    }

    /// [`Bch::stored`], left-aligned: the first stored bit in bit 63.
    fn stored_al(&self, buf: &[u8], ecc_start: usize) -> u64 {
        let mut p = 0u64;
        for j in 0..64 {
            p = (p << 1) | u64::from(j < self.deg as usize && bit(buf, ecc_start + j));
        }
        p
    }

    /// Writes the parity of the data bits at `ecc_start` (tests, and the firmware's own
    /// self-check; the loader never writes NAND).
    pub fn encode(&self, buf: &mut [u8], start: usize, len: usize, ecc_start: usize) {
        let r = self.remainder(buf, start, len);
        for j in 0..self.deg as usize {
            let k = self.deg as usize - 1 - j;
            let v = (r >> k) & 1 == 1;
            if bit(buf, ecc_start + j) != v {
                flip(buf, ecc_start + j);
            }
        }
    }

    /// Checks a chunk (data bits at `start`, `len` of them, parity at `ecc_start`). On
    /// [`Decoded::Corrected`]`(n)`, `out[..n]` holds the stream indices of the bits to flip,
    /// counted from the first data bit (parity bits numbered `len ..`), ascending. The buffer is
    /// not changed.
    pub fn decode(&self, buf: &[u8], start: usize, len: usize, ecc_start: usize, out: &mut [usize; 4]) -> Decoded {
        let rem = self.remainder_al(buf, start, len) ^ self.stored_al(buf, ecc_start);
        if rem == 0 {
            return Decoded::Clean;
        }
        let total = len + self.deg as usize;
        if total > N {
            return Decoded::Uncorrectable;
        }
        let t = self.t as usize;
        let t2 = 2 * t;
        // Syndromes S_i = R(α^i), i = 1 .. 2t (Horner over the remainder's coefficients).
        let mut s = [0u16; 2 * T_MAX as usize + 1];
        for (i, si) in s.iter_mut().enumerate().take(t2 + 1).skip(1) {
            let a = gf_pow(ALPHA, i);
            let mut v = 0u16;
            // The remainder's coefficients from x^(deg-1) down (left-aligned: bit 63 first).
            let mut x = rem;
            for _ in 0..self.deg {
                v = gf_mul(v, a);
                if x >> 63 == 1 {
                    v ^= 1;
                }
                x <<= 1;
            }
            *si = v;
        }
        // Berlekamp–Massey (as the layout crate).
        const W: usize = 2 * T_MAX as usize + 2;
        let mut c = [0u16; W];
        let mut b = [0u16; W];
        c[0] = 1;
        b[0] = 1;
        let mut l = 0usize;
        let mut shift = 1usize;
        let mut bd: u16 = 1;
        for r in 0..t2 {
            let mut d = s[r + 1];
            for i in 1..l + 1 {
                d ^= gf_mul(c[i], s[r + 1 - i]);
            }
            if d == 0 {
                shift += 1;
                continue;
            }
            let coef = gf_div(d, bd);
            let prev = c;
            for i in 0..(t2 + 2 - shift) {
                c[i + shift] ^= gf_mul(coef, b[i]);
            }
            if 2 * l <= r {
                l = r + 1 - l;
                b = prev;
                bd = d;
                shift = 1;
            } else {
                shift += 1;
            }
        }
        if l > t || c[l] == 0 {
            return Decoded::Uncorrectable;
        }
        // Chien search over the shortened code: an error at power p when Λ(α^-p) = 0, i.e. at
        // stream index total - 1 - p. term_i = c_i · α^(-i·p), stepped by α^(-i).
        let mut term = [0u16; T_MAX as usize + 1];
        let mut step = [0u16; T_MAX as usize + 1];
        for i in 0..l + 1 {
            term[i] = c[i];
            step[i] = gf_pow(ALPHA, mod_n(N - mod_n(i)));
        }
        let mut found = 0usize;
        for p in 0..total {
            let mut v = 0u16;
            for tv in term.iter().take(l + 1) {
                v ^= *tv;
            }
            if v == 0 {
                if found == l {
                    return Decoded::Uncorrectable;
                }
                out[found] = total - 1 - p;
                found += 1;
            }
            for i in 1..l + 1 {
                term[i] = gf_mul(term[i], step[i]);
            }
        }
        if found != l {
            return Decoded::Uncorrectable;
        }
        // p ascending gives the indices descending: reversed, ascending (no sort routine in the
        // first stage's 9 pages).
        out[..found].reverse();
        Decoded::Corrected(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(len: usize, seed: u32) -> Vec<u8> {
        let mut x = seed;
        (0..len)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 16) as u8
            })
            .collect()
    }

    #[test]
    fn field_basics() {
        assert_eq!(gf_pow(ALPHA, N), 1);
        assert_eq!(gf_mul(gf_pow(ALPHA, 100), gf_pow(ALPHA, N - 100)), 1);
        assert_eq!(gf_div(gf_pow(ALPHA, 7), gf_pow(ALPHA, 3)), gf_pow(ALPHA, 4));
        for t in 1..=4 {
            assert_eq!(Bch::new(t).unwrap().ecc_bits(), 13 * t as usize);
        }
        assert!(Bch::new(0).is_none());
        assert!(Bch::new(5).is_none());
    }

    /// The parity is the layout crate's (kobs/U-Boot bit order), at aligned and unaligned starts.
    #[test]
    fn parity_matches_the_layout_codec() {
        for t in [2u32, 4] {
            let ours = Bch::new(t).unwrap();
            let theirs = prisme_g2_layout::bch::Bch::new(13, t).unwrap();
            for (start, len) in [(0usize, 4096usize), (4, 4096), (3, 4384), (0, 4384), (7, 1024)] {
                let total = start + len + ours.ecc_bits();
                let mut a = sample(total.div_ceil(8) + 1, t + start as u32);
                let mut b = a.clone();
                ours.encode(&mut a, start, len, start + len);
                theirs.encode(&mut b, start, len, start + len);
                assert_eq!(a, b, "t={t} start={start} len={len}");
                let mut out = [0usize; 4];
                assert_eq!(ours.decode(&a, start, len, start + len, &mut out), Decoded::Clean);
            }
        }
    }

    #[test]
    fn corrects_up_to_t_like_the_layout_codec() {
        let ours = Bch::new(4).unwrap();
        let theirs = prisme_g2_layout::bch::Bch::new(13, 4).unwrap();
        for (start, len) in [(0usize, 4384usize), (4, 4096), (5, 4096)] {
            let total = start + len + 52;
            let mut buf = sample(total.div_ceil(8) + 1, 9);
            ours.encode(&mut buf, start, len, start + len);
            for n in 1..=4usize {
                for seed in 0..20usize {
                    let mut bad = buf.clone();
                    let mut want: Vec<usize> = (0..n).map(|i| (i * 7919 + seed * 131 + 13) % (len + 52)).collect();
                    want.sort_unstable();
                    want.dedup();
                    for &i in &want {
                        flip(&mut bad, start + i);
                    }
                    let mut out = [0usize; 4];
                    let d = ours.decode(&bad, start, len, start + len, &mut out);
                    assert_eq!(d, Decoded::Corrected(want.len()), "start={start} n={n} seed={seed}");
                    assert_eq!(&out[..want.len()], &want[..]);
                    match theirs.decode(&bad, start, len, start + len) {
                        prisme_g2_layout::bch::Decoded::Corrected(v) => assert_eq!(v, want),
                        other => panic!("layout codec: {other:?}"),
                    }
                }
            }
            // Five errors: never reported clean, never "corrected" with more than t flips.
            let mut bad = buf.clone();
            for i in 0..5 {
                flip(&mut bad, start + i * 977);
            }
            let mut out = [0usize; 4];
            match ours.decode(&bad, start, len, start + len, &mut out) {
                Decoded::Clean => panic!("5 errors seen as clean"),
                Decoded::Corrected(k) => assert!(k <= 4),
                Decoded::Uncorrectable => {}
            }
        }
    }
}
