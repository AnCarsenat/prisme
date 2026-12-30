//! The HP restore protocol on the data port (the calculator's second USB serial port, `ttyGS1`).
//!
//! The frames are the backup's (`prisme_g2_backup::proto`); the requests are ASCII lines (at
//! most 80 characters):
//!
//! | Request | Answer |
//! |---|---|
//! | `HELLO` | one `Info` frame: the tool, the window, the geometry, both MTD devices, Linux's bad blocks of the window, the kernel's NAND lines |
//! | `HASH first count` | per block (inside the window) one `Hash` frame (raw read, SHA-256, per-page status), then `End` |
//! | `RAW first count` | per block (inside the window) one `Raw` frame (every page as stored), then `End` |
//! | `BEGIN first last` | declares the plan: a range of the window (`Info` `plan=…`, or `Error`); it replaces any earlier plan |
//! | `WRITE block sha256` | `block` inside the plan, after the last written. An `Info` frame `ready=1`; the computer sends ONE `Raw` frame, that block's raw image; the calculator checks it, writes it ([`crate::plan::write_block`]) and answers one `End` frame with the result |
//! | `ERASE block` | as `WRITE` with an all-0xFF image, which the calculator makes itself (nothing sent): the block erased and checked erased |
//!
//! Anything else gets an `Error` frame. `WRITE` and `ERASE` are the only requests that write; the
//! computer sends them after the owner typed `RESTORE HP OS` (or `PROVE RESTORE` for the proof).

use prisme_g2_backup::sha256::hex;

/// Protocol version (in the `Info` frame, `protocol=`).
pub const VERSION: u32 = 1;

/// A request from the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello,
    Hash(u32, u32),
    Raw(u32, u32),
    /// The plan's range.
    Begin(u32, u32),
    /// Write a block from the image that follows, whose SHA-256 is given.
    Write(u32, [u8; 32]),
    /// Erase a block (and check it reads erased).
    Erase(u32),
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

fn num(s: &str) -> Option<u32> {
    if !s.is_empty() && s.len() <= 6 && s.bytes().all(|c| c.is_ascii_digit()) {
        s.parse().ok()
    } else {
        None
    }
}

impl Request {
    /// The request line (with its newline).
    pub fn line(&self) -> String {
        match self {
            Request::Hello => "HELLO\n".into(),
            Request::Hash(a, n) => format!("HASH {a} {n}\n"),
            Request::Raw(a, n) => format!("RAW {a} {n}\n"),
            Request::Begin(a, b) => format!("BEGIN {a} {b}\n"),
            Request::Write(b, h) => format!("WRITE {b} {}\n", hex(h)),
            Request::Erase(b) => format!("ERASE {b}\n"),
        }
    }

    /// Parse a request line (without its newline). `None`: not a request.
    pub fn parse(line: &str) -> Option<Request> {
        let w: Vec<&str> = line.split_ascii_whitespace().collect();
        match w.as_slice() {
            ["HELLO"] => Some(Request::Hello),
            ["HASH", a, n] => Some(Request::Hash(num(a)?, num(n)?)),
            ["RAW", a, n] => Some(Request::Raw(num(a)?, num(n)?)),
            ["BEGIN", a, b] => Some(Request::Begin(num(a)?, num(b)?)),
            ["WRITE", b, h] => Some(Request::Write(num(b)?, parse_hex32(h)?)),
            ["ERASE", b] => Some(Request::Erase(num(b)?)),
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
            Request::Hash(4, 4092),
            Request::Raw(4095, 1),
            Request::Begin(4, 4095),
            Request::Write(900, h),
            Request::Erase(1200),
        ] {
            assert!(r.line().len() <= 81);
            assert_eq!(Request::parse(r.line().trim_end()), Some(r));
        }
        for bad in [
            "",
            "ERASE",
            "ERASE 9 9",
            "WRITE 900",
            "WRITE x 0000000000000000000000000000000000000000000000000000000000000000",
            "BEGIN",
            "BEGIN 4",
            "BEGIN 3210",
            "BEGIN -1 4095",
            "HASH 9999999999 1",
            "MARKBAD 900",
        ] {
            assert_eq!(Request::parse(bad), None, "{bad}");
        }
    }
}
