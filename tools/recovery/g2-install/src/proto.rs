//! The install protocol on the data port (the calculator's second USB serial port, `ttyGS1`).
//!
//! The frames are the backup's (`prisme_g2_backup::proto`); the requests are ASCII lines (at
//! most 80 characters):
//!
//! | Request | Answer |
//! |---|---|
//! | `HELLO` | one `Info` frame: the tool, the window, the geometry, both MTD devices, the kernel's NAND lines, the SHA-256 of blocks 0..3 now |
//! | `HASH first count` | per block (inside 0..3) one `Hash` frame (raw read, SHA-256, per-page status), then `End` |
//! | `RAW first count` | per block (inside 0..3) one `Raw` frame (every page as stored), then `End` |
//! | `BEGIN 3210` | declares the plan: the blocks to write, strictly descending (`Info` `plan=…`, or `Error`); it replaces any earlier plan |
//! | `WRITE block sha256` | `block` must be the plan's next. An `Info` frame `ready=1`; the computer sends ONE `Raw` frame, that block's raw image; the calculator checks it (frame SHA-256, length, the SHA-256 given), writes it ([`crate::plan::write_block`]) and answers one `End` frame with the result |
//!
//! Anything else gets an `Error` frame. `WRITE` is the only request that writes; the computer
//! sends it after the owner typed `INSTALL LOADER` or `UNINSTALL LOADER`.

use prisme_g2_backup::sha256::hex;

/// Protocol version (in the `Info` frame, `protocol=`).
pub const VERSION: u32 = 1;

/// A request from the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello,
    Hash(u32, u32),
    Raw(u32, u32),
    /// The plan's blocks, in order.
    Begin(Vec<u32>),
    /// Write a block from the image that follows, whose SHA-256 is given.
    Write(u32, [u8; 32]),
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
            Request::Begin(b) => format!("BEGIN {}\n", b.iter().map(|x| x.to_string()).collect::<String>()),
            Request::Write(b, h) => format!("WRITE {b} {}\n", hex(h)),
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
            ["BEGIN", digits] if (1..=4).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit()) => {
                Some(Request::Begin(digits.bytes().map(|c| u32::from(c - b'0')).collect()))
            }
            ["WRITE", b, h] => Some(Request::Write(num(b)?, parse_hex32(h)?)),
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
        for r in [
            Request::Hello,
            Request::Hash(0, 4),
            Request::Raw(3, 1),
            Request::Begin(vec![3, 2, 1, 0]),
            Request::Begin(vec![1]),
            Request::Write(0, h),
        ] {
            assert!(r.line().len() <= 81);
            assert_eq!(Request::parse(r.line().trim_end()), Some(r));
        }
        for bad in [
            "",
            "ERASE 3",
            "RESTORE 3 abcd",
            "WRITE 3",
            "WRITE x 0000000000000000000000000000000000000000000000000000000000000000",
            "BEGIN",
            "BEGIN 32100",
            "BEGIN 3a",
            "MARKBAD 3",
        ] {
            assert_eq!(Request::parse(bad), None, "{bad}");
        }
    }
}
