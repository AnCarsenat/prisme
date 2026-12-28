//! The restore protocol on the data port (the calculator's second USB serial port, `ttyGS1`).
//!
//! The frames are the backup's (`prisme_g2_backup::proto`: `"P1BK" kind flags 0 0 block len
//! payload SHA-256`); the requests are ASCII lines:
//!
//! | Request | Answer |
//! |---|---|
//! | `HELLO` | one `Info` frame: the tool, the window, the geometry, both MTD devices, the kernel's NAND lines, the SHA-256 of blocks 0..3 as they read now |
//! | `HASH first count` | for each block (inside 0..3), one `Hash` frame (raw read, SHA-256 and per-page status), then `End` |
//! | `RAW first count` | for each block (inside 0..3), one `Raw` frame (every page as stored), then `End` |
//! | `RESTORE block sha256` | `block` must be the window (3). An `Info` frame `ready=1`; then the computer sends ONE `Raw` frame, block 3, the block's raw image (pages × (data + spare)); the calculator checks it (frame SHA-256, length, the SHA-256 given), restores it and answers one `End` frame with the result |
//!
//! Anything else gets an `Error` frame. `RESTORE` is the only request that writes; the
//! computer sends it once, after the owner typed `WRITE BLOCK 3`.

use prisme_g2_backup::sha256::hex;

/// Protocol version (in the `Info` frame, `protocol=`).
pub const VERSION: u32 = 1;

/// A request from the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Describe the tool and the NAND.
    Hello,
    /// Hashes of blocks (raw reads).
    Hash(u32, u32),
    /// Raw blocks.
    Raw(u32, u32),
    /// Restore a block from the image that follows, whose SHA-256 is given.
    Restore(u32, [u8; 32]),
}

fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

impl Request {
    /// The request line (with its newline).
    pub fn line(&self) -> String {
        match self {
            Request::Hello => "HELLO\n".into(),
            Request::Hash(a, n) => format!("HASH {a} {n}\n"),
            Request::Raw(a, n) => format!("RAW {a} {n}\n"),
            Request::Restore(b, h) => format!("RESTORE {b} {}\n", hex(h)),
        }
    }

    /// Parse a request line (without its newline). `None`: not a request.
    pub fn parse(line: &str) -> Option<Request> {
        let w: Vec<&str> = line.split_ascii_whitespace().collect();
        let num = |s: &str| s.parse::<u32>().ok();
        match w.as_slice() {
            ["HELLO"] => Some(Request::Hello),
            ["HASH", a, n] => Some(Request::Hash(num(a)?, num(n)?)),
            ["RAW", a, n] => Some(Request::Raw(num(a)?, num(n)?)),
            ["RESTORE", b, h] => Some(Request::Restore(num(b)?, parse_hex32(h)?)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_parse_and_print() {
        let h = [0xabu8; 32];
        for r in [Request::Hello, Request::Hash(0, 4), Request::Raw(3, 1), Request::Restore(3, h)] {
            assert_eq!(Request::parse(r.line().trim_end()), Some(r));
        }
        for bad in [
            "",
            "ERASE 3",
            "WRITE 3 0",
            "RESTORE 3",
            "RESTORE 3 abcd",
            "RESTORE x 0000000000000000000000000000000000000000000000000000000000000000",
            "RESTORE 3 zz00000000000000000000000000000000000000000000000000000000000000",
            "MARKBAD 3",
            "HASH 0",
        ] {
            assert_eq!(Request::parse(bad), None, "{bad}");
        }
    }
}
