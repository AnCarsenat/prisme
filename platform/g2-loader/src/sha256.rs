//! SHA-256 (FIPS 180-4), `no_std` and allocation-free: the boot menu checks every part of Pr1sme
//! loaded from the NAND region with it ([`crate::osimage`]), the installer computes the same digests
//! on the computer. The same algorithm as `tools/g2/backup/src/sha256.rs` (a test holds the two
//! equal); kept here because this crate depends on nothing.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
    0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
    0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
    0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
    0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
    0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

const H0: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];

/// A SHA-256 computation in progress.
#[derive(Clone)]
pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    used: usize,
    len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// A new, empty hash.
    pub const fn new() -> Self {
        Sha256 { h: H0, buf: [0; 64], used: 0, len: 0 }
    }

    /// Adds bytes.
    pub fn update(&mut self, mut data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        if self.used > 0 {
            let take = (64 - self.used).min(data.len());
            self.buf[self.used..self.used + take].copy_from_slice(&data[..take]);
            self.used += take;
            data = &data[take..];
            if self.used < 64 {
                return;
            }
            let block = self.buf;
            compress(&mut self.h, &block);
            self.used = 0;
        }
        let mut chunks = data.chunks_exact(64);
        for block in &mut chunks {
            // (Always 64 bytes: no copy.)
            if let Ok(b) = <&[u8; 64]>::try_from(block) {
                compress(&mut self.h, b);
            }
        }
        let rest = chunks.remainder();
        self.buf[..rest.len()].copy_from_slice(rest);
        self.used = rest.len();
    }

    /// The digest.
    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.len.wrapping_mul(8);
        self.update(&[0x80]);
        while self.used != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        let mut out = [0u8; 32];
        for (o, h) in out.chunks_exact_mut(4).zip(self.h) {
            o.copy_from_slice(&h.to_be_bytes());
        }
        out
    }
}

/// Round `t` (a constant: every index below folds), the working variables named in their rotated
/// order so that no value moves between rounds (`d += t1`, `h = t1 + t2`; round `t + 1` names
/// them `h, a, b, c, d, e, f, g`). From round 16 on, the message schedule's word `t` is made in
/// place in the 16-word window first.
macro_rules! round {
    ($w:ident, $a:ident, $b:ident, $c:ident, $d:ident, $e:ident, $f:ident, $g:ident, $h:ident, $t:expr) => {
        if $t >= 16 {
            let w15 = $w[($t + 1) & 15];
            let w2 = $w[($t + 14) & 15];
            let s0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
            let s1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
            $w[$t & 15] = $w[$t & 15].wrapping_add(s0).wrapping_add($w[($t + 9) & 15]).wrapping_add(s1);
        }
        let t1 = $h
            .wrapping_add($e.rotate_right(6) ^ $e.rotate_right(11) ^ $e.rotate_right(25))
            .wrapping_add($g ^ ($e & ($f ^ $g)))
            .wrapping_add(K[$t])
            .wrapping_add($w[$t & 15]);
        let t2 =
            ($a.rotate_right(2) ^ $a.rotate_right(13) ^ $a.rotate_right(22)).wrapping_add(($a & $b) | ($c & ($a | $b)));
        $d = $d.wrapping_add(t1);
        $h = t1.wrapping_add(t2);
    };
}

/// FIPS 180-4's compression of one block, its 64 rounds written out (constant indices, no moves
/// between rounds, the message schedule in a 16-word window): the boot menu hashes all of Pr1sme
/// with it (about 28 MB), so its speed is much of the load's (2026-12-31: about half of the 12 s;
/// the loop form spent most of its time moving the eight working variables through the stack).
/// The known answers and the backup tool's implementation hold it to the standard (below).
#[allow(clippy::identity_op, clippy::erasing_op)]
fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 16];
    for (i, c) in block.chunks_exact(4).enumerate() {
        w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
    round!(w, a, b, c, d, e, f, g, hh, 0);
    round!(w, hh, a, b, c, d, e, f, g, 1);
    round!(w, g, hh, a, b, c, d, e, f, 2);
    round!(w, f, g, hh, a, b, c, d, e, 3);
    round!(w, e, f, g, hh, a, b, c, d, 4);
    round!(w, d, e, f, g, hh, a, b, c, 5);
    round!(w, c, d, e, f, g, hh, a, b, 6);
    round!(w, b, c, d, e, f, g, hh, a, 7);
    round!(w, a, b, c, d, e, f, g, hh, 8);
    round!(w, hh, a, b, c, d, e, f, g, 9);
    round!(w, g, hh, a, b, c, d, e, f, 10);
    round!(w, f, g, hh, a, b, c, d, e, 11);
    round!(w, e, f, g, hh, a, b, c, d, 12);
    round!(w, d, e, f, g, hh, a, b, c, 13);
    round!(w, c, d, e, f, g, hh, a, b, 14);
    round!(w, b, c, d, e, f, g, hh, a, 15);
    round!(w, a, b, c, d, e, f, g, hh, 16);
    round!(w, hh, a, b, c, d, e, f, g, 17);
    round!(w, g, hh, a, b, c, d, e, f, 18);
    round!(w, f, g, hh, a, b, c, d, e, 19);
    round!(w, e, f, g, hh, a, b, c, d, 20);
    round!(w, d, e, f, g, hh, a, b, c, 21);
    round!(w, c, d, e, f, g, hh, a, b, 22);
    round!(w, b, c, d, e, f, g, hh, a, 23);
    round!(w, a, b, c, d, e, f, g, hh, 24);
    round!(w, hh, a, b, c, d, e, f, g, 25);
    round!(w, g, hh, a, b, c, d, e, f, 26);
    round!(w, f, g, hh, a, b, c, d, e, 27);
    round!(w, e, f, g, hh, a, b, c, d, 28);
    round!(w, d, e, f, g, hh, a, b, c, 29);
    round!(w, c, d, e, f, g, hh, a, b, 30);
    round!(w, b, c, d, e, f, g, hh, a, 31);
    round!(w, a, b, c, d, e, f, g, hh, 32);
    round!(w, hh, a, b, c, d, e, f, g, 33);
    round!(w, g, hh, a, b, c, d, e, f, 34);
    round!(w, f, g, hh, a, b, c, d, e, 35);
    round!(w, e, f, g, hh, a, b, c, d, 36);
    round!(w, d, e, f, g, hh, a, b, c, 37);
    round!(w, c, d, e, f, g, hh, a, b, 38);
    round!(w, b, c, d, e, f, g, hh, a, 39);
    round!(w, a, b, c, d, e, f, g, hh, 40);
    round!(w, hh, a, b, c, d, e, f, g, 41);
    round!(w, g, hh, a, b, c, d, e, f, 42);
    round!(w, f, g, hh, a, b, c, d, e, 43);
    round!(w, e, f, g, hh, a, b, c, d, 44);
    round!(w, d, e, f, g, hh, a, b, c, 45);
    round!(w, c, d, e, f, g, hh, a, b, 46);
    round!(w, b, c, d, e, f, g, hh, a, 47);
    round!(w, a, b, c, d, e, f, g, hh, 48);
    round!(w, hh, a, b, c, d, e, f, g, 49);
    round!(w, g, hh, a, b, c, d, e, f, 50);
    round!(w, f, g, hh, a, b, c, d, e, 51);
    round!(w, e, f, g, hh, a, b, c, d, 52);
    round!(w, d, e, f, g, hh, a, b, c, 53);
    round!(w, c, d, e, f, g, hh, a, b, 54);
    round!(w, b, c, d, e, f, g, hh, a, 55);
    round!(w, a, b, c, d, e, f, g, hh, 56);
    round!(w, hh, a, b, c, d, e, f, g, 57);
    round!(w, g, hh, a, b, c, d, e, f, 58);
    round!(w, f, g, hh, a, b, c, d, e, 59);
    round!(w, e, f, g, hh, a, b, c, d, 60);
    round!(w, d, e, f, g, hh, a, b, c, 61);
    round!(w, c, d, e, f, g, hh, a, b, 62);
    round!(w, b, c, d, e, f, g, hh, a, 63);
    for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
        *x = x.wrapping_add(y);
    }
}

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut s = Sha256::new();
    s.update(data);
    s.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_g2_backup::sha256 as reference;

    #[test]
    fn known_answers_and_the_backups_implementation() {
        assert_eq!(reference::hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(reference::hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let data: Vec<u8> = (0..70_000u32).map(|i| (i * 13 + 5) as u8).collect();
        for len in [0, 1, 55, 56, 63, 64, 65, 2048, 4097, 70_000] {
            assert_eq!(sha256(&data[..len]), reference::sha256(&data[..len]), "len {len}");
        }
        for split in [0, 1, 63, 64, 2047, 2048, 2049] {
            let mut s = Sha256::new();
            s.update(&data[..split]);
            s.update(&data[split..5000]);
            assert_eq!(s.finish(), reference::sha256(&data[..5000]), "split {split}");
        }
    }
}
