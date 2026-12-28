//! The backup protocol on the data port (the calculator's second USB serial port, `ttyGS1`).
//!
//! The computer asks, the calculator answers. Requests are ASCII lines:
//!
//! | Request | Answer |
//! |---|---|
//! | `HELLO` | one [`Kind::Info`] frame: the reader's version, the NAND geometry, the bad blocks, the read-only checks, the kernel's NAND messages |
//! | `RAW first count` | for each block, one [`Kind::Raw`] frame (every page as stored on the chip: data area then spare area, no ECC), then one [`Kind::End`] |
//! | `HASH first count` | for each block, one [`Kind::Hash`] frame (the block read again, raw: its SHA-256 only), then one [`Kind::End`] |
//! | `ECC first count` | for each block, one [`Kind::Ecc`] frame (the data areas through Linux's ECC, with per-page correction counts), then one [`Kind::End`] |
//! | `STOP` | during a range: the range ends after the current block (its `End` says `aborted=1`) |
//!
//! Anything else gets a [`Kind::Error`] frame. Every frame is
//! `"P1BK" kind flags 0 0 block:u32le length:u32le payload SHA-256(header ‖ payload)`, so the
//! computer detects a damaged frame, asks again, and never takes a damaged block. There is no
//! request that writes anything: the reader has none to offer.

use crate::sha256::Sha256;

/// The first four bytes of a frame.
pub const MAGIC: [u8; 4] = *b"P1BK";
/// Protocol version (in the `Info` frame).
pub const VERSION: u32 = 1;
/// Header size.
pub const HEADER: usize = 16;
/// Trailer (SHA-256) size.
pub const TRAILER: usize = 32;
/// Largest payload accepted (a 128 KiB block of 64 pages of 2112 bytes is 135168 bytes).
pub const MAX_PAYLOAD: usize = 1 << 20;
/// Longest request line.
pub const MAX_LINE: usize = 80;

/// What a frame carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `HELLO`'s answer: `key=value` lines.
    Info = 1,
    /// One block, raw: pages (data + spare) then a status per page.
    Raw = 2,
    /// One block's SHA-256 (raw read) then a status per page.
    Hash = 3,
    /// One block through ECC: data areas then per-page statistics.
    Ecc = 4,
    /// End of a range: `key=value` lines.
    End = 5,
    /// A refused request: text.
    Error = 6,
}

impl Kind {
    /// From the header byte.
    pub fn from_u8(b: u8) -> Option<Kind> {
        Some(match b {
            1 => Kind::Info,
            2 => Kind::Raw,
            3 => Kind::Hash,
            4 => Kind::Ecc,
            5 => Kind::End,
            6 => Kind::Error,
            _ => return None,
        })
    }
}

/// Frame flag: Linux's bad-block table (built in RAM from the factory markers) says the block
/// is bad. It is read all the same.
pub const FLAG_BAD: u8 = 1;
/// Frame flag: at least one page of the block could not be read (its status is not 0).
pub const FLAG_READ_ERROR: u8 = 2;
/// Frame flag (`Hash`): this read differs from the calculator's own hash of its last `RAW` read
/// of the block.
pub const FLAG_DIFFERS: u8 = 4;
/// Frame flag (`Hash`): the calculator has no earlier `RAW` read of the block to compare with.
pub const FLAG_NO_EARLIER: u8 = 8;

/// A frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// What it carries.
    pub kind: Kind,
    /// `FLAG_*` bits.
    pub flags: u8,
    /// The block (0 for `Info`, `End`, `Error`).
    pub block: u32,
    /// The payload.
    pub payload: Vec<u8>,
}

impl Frame {
    /// The frame's bytes on the wire.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + self.payload.len() + TRAILER);
        out.extend_from_slice(&MAGIC);
        out.push(self.kind as u8);
        out.push(self.flags);
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&self.block.to_le_bytes());
        out.extend_from_slice(&(self.payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.payload);
        let mut h = Sha256::new();
        h.update(&out);
        out.extend_from_slice(&h.finish());
        out
    }
}

/// A header, read before the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// What the frame carries.
    pub kind: Kind,
    /// `FLAG_*` bits.
    pub flags: u8,
    /// The block.
    pub block: u32,
    /// Payload length.
    pub len: usize,
}

/// Why a frame was not accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// Not a frame header (bad magic, kind, reserved bytes or length).
    BadHeader,
    /// The SHA-256 trailer does not match: the frame was damaged on the way.
    BadHash,
}

/// Parse a 16-byte header.
pub fn parse_header(h: &[u8; HEADER]) -> Result<Header, FrameError> {
    if h[0..4] != MAGIC || h[6] != 0 || h[7] != 0 {
        return Err(FrameError::BadHeader);
    }
    let kind = Kind::from_u8(h[4]).ok_or(FrameError::BadHeader)?;
    let block = u32::from_le_bytes([h[8], h[9], h[10], h[11]]);
    let len = u32::from_le_bytes([h[12], h[13], h[14], h[15]]) as usize;
    if len > MAX_PAYLOAD {
        return Err(FrameError::BadHeader);
    }
    Ok(Header { kind, flags: h[5], block, len })
}

/// Check a whole frame (header, payload, trailer) and return it.
pub fn check_frame(header: &[u8; HEADER], payload: Vec<u8>, trailer: &[u8; TRAILER]) -> Result<Frame, FrameError> {
    let h = parse_header(header)?;
    if payload.len() != h.len {
        return Err(FrameError::BadHeader);
    }
    let mut s = Sha256::new();
    s.update(header);
    s.update(&payload);
    if s.finish() != *trailer {
        return Err(FrameError::BadHash);
    }
    Ok(Frame { kind: h.kind, flags: h.flags, block: h.block, payload })
}

/// A request from the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Describe the NAND.
    Hello,
    /// Raw blocks.
    Raw(u32, u32),
    /// Hashes of blocks read again.
    Hash(u32, u32),
    /// Blocks through ECC.
    Ecc(u32, u32),
    /// End the current range.
    Stop,
}

impl Request {
    /// The request line (with its newline).
    pub fn line(&self) -> String {
        match self {
            Request::Hello => "HELLO\n".into(),
            Request::Raw(a, n) => format!("RAW {a} {n}\n"),
            Request::Hash(a, n) => format!("HASH {a} {n}\n"),
            Request::Ecc(a, n) => format!("ECC {a} {n}\n"),
            Request::Stop => "STOP\n".into(),
        }
    }

    /// Parse a request line (without its newline). `None`: not a request.
    pub fn parse(line: &str) -> Option<Request> {
        let w: Vec<&str> = line.split_ascii_whitespace().collect();
        let num = |s: &str| s.parse::<u32>().ok();
        match w.as_slice() {
            ["HELLO"] => Some(Request::Hello),
            ["STOP"] => Some(Request::Stop),
            ["RAW", a, n] => Some(Request::Raw(num(a)?, num(n)?)),
            ["HASH", a, n] => Some(Request::Hash(num(a)?, num(n)?)),
            ["ECC", a, n] => Some(Request::Ecc(num(a)?, num(n)?)),
            _ => None,
        }
    }
}

/// `key=value` lines (`Info`, `End`) into pairs, in order.
pub fn parse_kv(payload: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(payload)
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

/// The value of `key` in `key=value` pairs.
pub fn kv<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Per-page status codes (`errno` values; 0 = read). Statuses are `i32` little-endian.
pub fn statuses(bytes: &[u8]) -> Vec<i32> {
    bytes.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// The ECC statistics of one page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EccPage {
    /// 0, or the `errno` of the read: `EUCLEAN` (117, bit flips corrected), `EBADMSG` (74, not
    /// correctable), another one (not read).
    pub status: i32,
    /// Bit flips corrected.
    pub corrected: u32,
    /// ECC steps that could not be corrected.
    pub uncorrectable: u32,
    /// Most bit flips in one ECC step.
    pub max_bitflips: u32,
}

impl EccPage {
    /// Size on the wire.
    pub const SIZE: usize = 16;

    /// Append to a payload.
    pub fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.status.to_le_bytes());
        out.extend_from_slice(&self.corrected.to_le_bytes());
        out.extend_from_slice(&self.uncorrectable.to_le_bytes());
        out.extend_from_slice(&self.max_bitflips.to_le_bytes());
    }

    /// Read from 16 bytes.
    pub fn get(b: &[u8]) -> EccPage {
        let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        EccPage { status: w(0) as i32, corrected: w(4), uncorrectable: w(8), max_bitflips: w(12) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_round_trips_and_a_damaged_one_is_refused() {
        let f = Frame { kind: Kind::Raw, flags: FLAG_BAD, block: 4095, payload: vec![7; 1000] };
        let b = f.encode();
        let h: [u8; HEADER] = b[..HEADER].try_into().unwrap();
        let t: [u8; TRAILER] = b[b.len() - TRAILER..].try_into().unwrap();
        let p = b[HEADER..b.len() - TRAILER].to_vec();
        assert_eq!(check_frame(&h, p.clone(), &t), Ok(f));
        let mut q = p.clone();
        q[500] ^= 0x10;
        assert_eq!(check_frame(&h, q, &t), Err(FrameError::BadHash));
        let mut hb = h;
        hb[0] = b'X';
        assert_eq!(parse_header(&hb), Err(FrameError::BadHeader));
        let mut hl = h;
        hl[12..16].copy_from_slice(&((MAX_PAYLOAD + 1) as u32).to_le_bytes());
        assert_eq!(parse_header(&hl), Err(FrameError::BadHeader));
    }

    #[test]
    fn requests_parse_and_print() {
        for r in [Request::Hello, Request::Stop, Request::Raw(0, 4096), Request::Hash(5, 1), Request::Ecc(0, 32)] {
            assert_eq!(Request::parse(r.line().trim_end()), Some(r));
        }
        for bad in ["", "AT", "RAW", "RAW 1", "RAW -1 2", "ERASE 0 1", "WRITE 0 1", "RAW 1 2 3"] {
            assert_eq!(Request::parse(bad), None, "{bad}");
        }
    }
}
