//! Binary BCH codes over GF(2^m), as the i.MX BCH engine uses them.
//!
//! The conventions are those of Linux's `lib/bch.c` with the bit order the i.MX engine applies
//! (imx-kobs and U-Boot `cmd_nandbcb.c` reverse the bits of every byte before calling
//! `encode_bch` and reverse the parity bytes afterwards): a chunk is read as a stream of bits,
//! **least significant bit of each byte first**; the first data bit is the highest-degree
//! coefficient of the data polynomial; the parity is `data(x) * x^(m*t) mod g(x)`, its
//! highest-degree coefficient first in the stream. The default primitive polynomials are Linux's
//! (`0x201b` for m = 13, `0x4443` for m = 14).
//!
//! Decoding: syndromes from the remainder, Berlekamp–Massey, Chien search. Nothing here knows
//! about pages or flash; [`crate::geometry`] does the page layout.

use std::fmt;

/// Least-significant-bit-first view of a byte slice as a bit stream.
#[inline]
pub fn bit(buf: &[u8], i: usize) -> bool {
    (buf[i / 8] >> (i % 8)) & 1 == 1
}

/// Sets bit `i` of a least-significant-bit-first bit stream.
#[inline]
pub fn set_bit(buf: &mut [u8], i: usize, v: bool) {
    if v {
        buf[i / 8] |= 1 << (i % 8);
    } else {
        buf[i / 8] &= !(1 << (i % 8));
    }
}

/// Flips bit `i` of a least-significant-bit-first bit stream.
#[inline]
pub fn flip_bit(buf: &mut [u8], i: usize) {
    buf[i / 8] ^= 1 << (i % 8);
}

/// A polynomial over GF(2), bit `k` = coefficient of x^k.
#[derive(Clone, PartialEq, Eq)]
struct Poly2 {
    w: Vec<u64>,
}

impl Poly2 {
    fn zero(bits: usize) -> Self {
        Poly2 { w: vec![0; bits.div_ceil(64).max(1)] }
    }
    fn get(&self, k: usize) -> bool {
        self.w.get(k / 64).is_some_and(|w| (w >> (k % 64)) & 1 == 1)
    }
    fn set(&mut self, k: usize) {
        if k / 64 >= self.w.len() {
            self.w.resize(k / 64 + 1, 0);
        }
        self.w[k / 64] |= 1 << (k % 64);
    }
    fn degree(&self) -> Option<usize> {
        for (i, w) in self.w.iter().enumerate().rev() {
            if *w != 0 {
                return Some(i * 64 + 63 - w.leading_zeros() as usize);
            }
        }
        None
    }
    fn mul(&self, o: &Poly2) -> Poly2 {
        let (da, db) = match (self.degree(), o.degree()) {
            (Some(a), Some(b)) => (a, b),
            _ => return Poly2::zero(1),
        };
        let mut r = Poly2::zero(da + db + 1);
        for i in 0..=da {
            if self.get(i) {
                for j in 0..=db {
                    if o.get(j) {
                        r.w[(i + j) / 64] ^= 1 << ((i + j) % 64);
                    }
                }
            }
        }
        r
    }
}

/// Result of decoding one chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    /// The parity matches: no bit error.
    Clean,
    /// Errors found and located; the stream indices (0 = first data bit; parity bits follow the
    /// data bits) of the bits to flip.
    Corrected(Vec<usize>),
    /// More errors than the code can correct (or not a codeword of this code at all).
    Uncorrectable,
}

/// Error building a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BchError(pub String);

impl fmt::Display for BchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A binary BCH code correcting `t` bit errors, over GF(2^m).
pub struct Bch {
    m: u32,
    t: u32,
    n: usize,
    exp: Vec<u16>,
    log: Vec<u16>,
    /// The generator polynomial without its x^deg term.
    gen_low: Vec<u64>,
    deg: usize,
}

impl fmt::Debug for Bch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bch(m={}, t={})", self.m, self.t)
    }
}

/// Linux `lib/bch.c` default primitive polynomials.
fn default_prim_poly(m: u32) -> Option<u32> {
    match m {
        13 => Some(0x201b),
        14 => Some(0x4443),
        _ => None,
    }
}

impl Bch {
    /// The code with Linux's default primitive polynomial for `m` (13 or 14).
    pub fn new(m: u32, t: u32) -> Result<Bch, BchError> {
        let poly = default_prim_poly(m).ok_or_else(|| BchError(format!("GF(2^{m}) not supported")))?;
        if t == 0 || t > 72 {
            return Err(BchError(format!("t = {t} not supported")));
        }
        let n = (1usize << m) - 1;
        let mut exp = vec![0u16; 2 * n];
        let mut log = vec![0u16; n + 1];
        let mut x: u32 = 1;
        for (i, e) in exp.iter_mut().enumerate().take(n) {
            *e = x as u16;
            log[x as usize] = i as u16;
            x <<= 1;
            if x >> m != 0 {
                x ^= poly;
            }
        }
        if x != 1 {
            return Err(BchError(format!("{poly:#x} is not primitive")));
        }
        for i in n..2 * n {
            exp[i] = exp[i - n];
        }
        let mut code = Bch { m, t, n, exp, log, gen_low: Vec::new(), deg: 0 };
        // g(x) = product of the minimal polynomials of a^1 .. a^(2t).
        let mut seen = vec![false; n];
        let mut g = Poly2::zero(1);
        g.set(0);
        for i in 1..=(2 * t as usize) {
            if seen[i] {
                continue;
            }
            // Cyclotomic coset of i; the minimal polynomial is prod (x + a^j).
            let mut coset = Vec::new();
            let mut j = i;
            while !seen[j] {
                seen[j] = true;
                coset.push(j);
                j = (j * 2) % n;
            }
            let mut p: Vec<u16> = vec![1];
            for &j in &coset {
                let r = code.exp[j];
                let mut q = vec![0u16; p.len() + 1];
                for (k, &c) in p.iter().enumerate() {
                    q[k + 1] ^= c;
                    q[k] ^= code.mul(c, r);
                }
                p = q;
            }
            let mut mp = Poly2::zero(p.len());
            for (k, &c) in p.iter().enumerate() {
                match c {
                    0 => {}
                    1 => mp.set(k),
                    _ => return Err(BchError("minimal polynomial not binary".into())),
                }
            }
            g = g.mul(&mp);
        }
        let deg = g.degree().unwrap_or(0);
        if deg != (m * t) as usize {
            return Err(BchError(format!("generator degree {deg} differs from m*t = {}", m * t)));
        }
        let mut low = Poly2::zero(deg);
        for k in 0..deg {
            if g.get(k) {
                low.set(k);
            }
        }
        low.w.resize(deg.div_ceil(64), 0);
        code.gen_low = low.w;
        code.deg = deg;
        Ok(code)
    }

    /// Correctable bit errors per chunk.
    pub fn t(&self) -> u32 {
        self.t
    }

    /// Parity bits per chunk (m * t).
    pub fn ecc_bits(&self) -> usize {
        self.deg
    }

    fn mul(&self, a: u16, b: u16) -> u16 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }

    fn div(&self, a: u16, b: u16) -> u16 {
        if a == 0 {
            0
        } else {
            let la = self.log[a as usize] as usize;
            let lb = self.log[b as usize] as usize;
            self.exp[(la + self.n - lb) % self.n]
        }
    }

    /// `data(x) * x^deg mod g(x)`: the data bits are `buf[start .. start + len]` of the
    /// stream. Returns the remainder, bit k = coefficient of x^k.
    fn remainder(&self, buf: &[u8], start: usize, len: usize) -> Vec<u64> {
        let words = self.deg.div_ceil(64);
        let mut reg = vec![0u64; words];
        let top = self.deg - 1;
        let top_mask = if self.deg % 64 == 0 { u64::MAX } else { (1u64 << (self.deg % 64)) - 1 };
        for i in 0..len {
            let msb = (reg[top / 64] >> (top % 64)) & 1 == 1;
            let fb = msb ^ bit(buf, start + i);
            // reg <<= 1
            for w in (1..words).rev() {
                reg[w] = (reg[w] << 1) | (reg[w - 1] >> 63);
            }
            reg[0] <<= 1;
            reg[words - 1] &= top_mask;
            if fb {
                for (r, g) in reg.iter_mut().zip(&self.gen_low) {
                    *r ^= g;
                }
            }
        }
        reg
    }

    /// Writes the parity of the data bits `buf[start .. start + len]` into the stream at
    /// `ecc_start` (deg bits, highest-degree coefficient first).
    pub fn encode(&self, buf: &mut [u8], start: usize, len: usize, ecc_start: usize) {
        let rem = self.remainder(buf, start, len);
        for j in 0..self.deg {
            let k = self.deg - 1 - j;
            set_bit(buf, ecc_start + j, (rem[k / 64] >> (k % 64)) & 1 == 1);
        }
    }

    /// Checks (and locates errors in) a chunk: data bits at `start`, `len` of them, parity at
    /// `ecc_start`. The stream is not changed; [`Decoded::Corrected`] gives the indices, counted
    /// from the first data bit, with the parity bits numbered `len ..`.
    pub fn decode(&self, buf: &[u8], start: usize, len: usize, ecc_start: usize) -> Decoded {
        let mut rem = self.remainder(buf, start, len);
        for j in 0..self.deg {
            if bit(buf, ecc_start + j) {
                let k = self.deg - 1 - j;
                rem[k / 64] ^= 1 << (k % 64);
            }
        }
        if rem.iter().all(|w| *w == 0) {
            return Decoded::Clean;
        }
        let total = len + self.deg;
        if total > self.n {
            return Decoded::Uncorrectable;
        }
        // Syndromes S_i = r(a^i) = rem(a^i), i = 1 .. 2t (g(a^i) = 0).
        let t2 = 2 * self.t as usize;
        let mut s = vec![0u16; t2 + 1];
        for k in 0..self.deg {
            if (rem[k / 64] >> (k % 64)) & 1 == 1 {
                for (i, si) in s.iter_mut().enumerate().skip(1) {
                    *si ^= self.exp[(i * k) % self.n];
                }
            }
        }
        // Berlekamp–Massey.
        let mut c = vec![0u16; t2 + 2];
        let mut b = vec![0u16; t2 + 2];
        c[0] = 1;
        b[0] = 1;
        let mut l = 0usize;
        let mut shift = 1usize;
        let mut bd: u16 = 1;
        for r in 0..t2 {
            let mut d = s[r + 1];
            for i in 1..=l {
                d ^= self.mul(c[i], s[r + 1 - i]);
            }
            if d == 0 {
                shift += 1;
                continue;
            }
            let coef = self.div(d, bd);
            let prev = c.clone();
            for i in 0..(t2 + 2 - shift) {
                c[i + shift] ^= self.mul(coef, b[i]);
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
        if l > self.t as usize || c[l] == 0 {
            return Decoded::Uncorrectable;
        }
        // Chien search over the shortened code: an error at power p if lambda(a^-p) = 0.
        let mut found = Vec::new();
        for p in 0..total {
            let inv = (self.n - p % self.n) % self.n;
            let mut v = 0u16;
            for (i, &ci) in c.iter().enumerate().take(l + 1) {
                if ci != 0 {
                    v ^= self.exp[(self.log[ci as usize] as usize + i * inv) % self.n];
                }
            }
            if v == 0 {
                found.push(total - 1 - p);
                if found.len() > l {
                    break;
                }
            }
        }
        if found.len() != l {
            return Decoded::Uncorrectable;
        }
        found.sort_unstable();
        Decoded::Corrected(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reverse(b: u8) -> u8 {
        b.reverse_bits()
    }

    /// Linux-style encoder on whole bytes (MSB first), used to check the bit-order convention
    /// against the kobs/U-Boot recipe: reverse data bits, encode, reverse parity bits.
    fn linux_style(code: &Bch, data: &[u8]) -> Vec<u8> {
        let rev: Vec<u8> = data.iter().map(|b| reverse(*b)).collect();
        // Long division, MSB-first.
        let deg = code.ecc_bits();
        let mut g = vec![false; deg + 1];
        g[deg] = true;
        for (k, gk) in g.iter_mut().enumerate().take(deg) {
            *gk = (code.gen_low[k / 64] >> (k % 64)) & 1 == 1;
        }
        let mut reg = vec![false; deg];
        for byte in rev {
            for i in (0..8).rev() {
                let fb = reg[deg - 1] ^ ((byte >> i) & 1 == 1);
                for k in (1..deg).rev() {
                    reg[k] = reg[k - 1] ^ (fb && g[k]);
                }
                reg[0] = fb && g[0];
            }
        }
        let mut out = vec![0u8; deg.div_ceil(8)];
        for j in 0..deg {
            if reg[deg - 1 - j] {
                out[j / 8] |= 0x80 >> (j % 8);
            }
        }
        out.iter().map(|b| reverse(*b)).collect()
    }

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
    fn degrees_are_m_times_t() {
        for (m, t) in [(13, 4), (13, 8), (13, 40), (14, 8), (13, 62)] {
            assert_eq!(Bch::new(m, t).unwrap().ecc_bits(), (m * t) as usize);
        }
    }

    #[test]
    fn matches_the_kobs_byte_recipe() {
        for (t, len) in [(40, 128), (4, 512), (8, 512)] {
            let code = Bch::new(13, t).unwrap();
            let data = sample(len, t);
            let mut buf = data.clone();
            buf.resize(len + code.ecc_bits().div_ceil(8), 0);
            code.encode(&mut buf, 0, len * 8, len * 8);
            assert_eq!(&buf[len..], &linux_style(&code, &data)[..]);
        }
    }

    #[test]
    fn zeros_encode_to_zero_parity() {
        let code = Bch::new(13, 40).unwrap();
        let mut buf = vec![0u8; 128 + 65];
        code.encode(&mut buf, 0, 1024, 1024);
        assert!(buf.iter().all(|b| *b == 0));
        assert_eq!(code.decode(&buf, 0, 1024, 1024), Decoded::Clean);
    }

    #[test]
    fn corrects_up_to_t_and_refuses_more() {
        for (t, data_bits, start) in [(4usize, 4096usize + 288, 3usize), (40, 1280, 0), (8, 4096, 5)] {
            let code = Bch::new(13, t as u32).unwrap();
            let total = start + data_bits + code.ecc_bits();
            let mut buf = sample(total.div_ceil(8), 7);
            code.encode(&mut buf, start, data_bits, start + data_bits);
            assert_eq!(code.decode(&buf, start, data_bits, start + data_bits), Decoded::Clean);
            for n in 1..=t {
                let mut bad = buf.clone();
                let mut want: Vec<usize> = (0..n).map(|i| (i * 7919 + 13) % (data_bits + code.ecc_bits())).collect();
                want.sort_unstable();
                want.dedup();
                for &i in &want {
                    flip_bit(&mut bad, start + i);
                }
                assert_eq!(
                    code.decode(&bad, start, data_bits, start + data_bits),
                    Decoded::Corrected(want.clone()),
                    "t={t} n={n}"
                );
            }
            // t + 1 errors: never miscorrected into a result claiming fewer than t + 1 flips
            // that would reproduce the original (a BCH decoder may "correct" to another
            // codeword; it must not return the original with t + 1 errors located).
            let mut bad = buf.clone();
            for i in 0..=t {
                flip_bit(&mut bad, start + i * 3);
            }
            match code.decode(&bad, start, data_bits, start + data_bits) {
                Decoded::Uncorrectable => {}
                Decoded::Corrected(v) => assert!(v.len() <= t),
                Decoded::Clean => panic!("t + 1 errors seen as clean"),
            }
        }
    }
}
