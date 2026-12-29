//! Pr1sme's external-app protocol, version 1: how a custom app's process draws and gets keys.
//!
//! The app writes to its standard output messages of an 8-byte header — `P` `D` kind `0`, the
//! payload's length (32 bits, little-endian) — then the payload:
//!
//! | kind | payload |
//! |---|---|
//! | `P` | the palette: 256 × (red, green, blue), [`PALETTE_LEN`] bytes |
//! | `F` | a frame: [`FRAME_W`] × [`FRAME_H`] palette indexes, row by row, [`FRAME_LEN`] bytes |
//!
//! and after each frame waits for pr1sme's acknowledgement. Pr1sme writes 2-byte messages to
//! its standard input: [`KEY_DOWN`] or [`KEY_UP`] and the key's number (HP's numbering,
//! [`prisme_hal::Key`]), [`FRAME_SHOWN`] and 0. Anything else from the app is a protocol error,
//! and pr1sme ends it.

use alloc::boxed::Box;
use alloc::vec::Vec;

pub const FRAME_W: usize = 320;
pub const FRAME_H: usize = 200;
pub const FRAME_LEN: usize = FRAME_W * FRAME_H;
pub const PALETTE_LEN: usize = 256 * 3;
const HEADER: usize = 8;

/// pr1sme -> app: a key went down.
pub const KEY_DOWN: u8 = 1;
/// pr1sme -> app: a key went up.
pub const KEY_UP: u8 = 2;
/// pr1sme -> app: the last frame is on screen.
pub const FRAME_SHOWN: u8 = 3;

/// A whole message from the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// RGB565 for each palette index.
    Palette(Box<[u16; 256]>),
    /// The frame's palette indexes.
    Frame(Vec<u8>),
}

/// Bytes from the app's output, put together into messages.
#[derive(Default)]
pub struct Parser {
    buf: Vec<u8>,
}

/// Convert 8-bit red, green, blue to RGB565.
pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

impl Parser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add bytes read from the app.
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// The next whole message, `Ok(None)` if more bytes are needed, `Err` on a protocol error
    /// (the app must be ended: what follows cannot be trusted).
    pub fn take(&mut self) -> Result<Option<Message>, &'static str> {
        if self.buf.len() < HEADER {
            return Ok(None);
        }
        let h = &self.buf[..HEADER];
        if &h[..2] != b"PD" || h[3] != 0 {
            return Err("not a message header");
        }
        let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
        let want = match h[2] {
            b'P' => PALETTE_LEN,
            b'F' => FRAME_LEN,
            _ => return Err("unknown message"),
        };
        if len != want {
            return Err("wrong message length");
        }
        if self.buf.len() < HEADER + len {
            return Ok(None);
        }
        let kind = h[2];
        let payload: Vec<u8> = self.buf.drain(..HEADER + len).skip(HEADER).collect();
        Ok(Some(if kind == b'P' {
            let mut pal = [0u16; 256];
            for (i, c) in payload.chunks_exact(3).enumerate() {
                pal[i] = rgb565(c[0], c[1], c[2]);
            }
            Message::Palette(Box::new(pal))
        } else {
            Message::Frame(payload)
        }))
    }
}

/// The header of a message (for tests and fake apps).
pub fn header(kind: u8, len: usize) -> [u8; HEADER] {
    let l = (len as u32).to_le_bytes();
    [b'P', b'D', kind, 0, l[0], l[1], l[2], l[3]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn messages_in_pieces() {
        let mut bytes = header(b'P', PALETTE_LEN).to_vec();
        let mut pal = vec![0u8; PALETTE_LEN];
        pal[3..6].copy_from_slice(&[255, 255, 255]);
        pal[6..9].copy_from_slice(&[255, 0, 0]);
        bytes.extend(&pal);
        bytes.extend(header(b'F', FRAME_LEN));
        bytes.extend((0..FRAME_LEN).map(|i| (i % 3) as u8));
        let mut p = Parser::new();
        let mut got = Vec::new();
        // In odd-sized pieces, as a pipe gives them.
        for chunk in bytes.chunks(4093) {
            p.push(chunk);
            while let Some(m) = p.take().unwrap() {
                got.push(m);
            }
        }
        assert_eq!(got.len(), 2);
        let Message::Palette(pal) = &got[0] else { panic!("palette first") };
        assert_eq!((pal[0], pal[1], pal[2]), (0, 0xffff, 0xf800));
        let Message::Frame(f) = &got[1] else { panic!("then a frame") };
        assert_eq!(f.len(), FRAME_LEN);
        assert_eq!(&f[..4], &[0, 1, 2, 0]);
        assert_eq!(p.take(), Ok(None));
    }

    #[test]
    fn protocol_errors() {
        for bad in [
            b"XD F\0\0\0\0".to_vec(),
            header(b'Q', 4).to_vec(),
            header(b'F', FRAME_LEN - 1).to_vec(),
            header(b'P', 1 << 30).to_vec(),
            {
                let mut h = header(b'F', FRAME_LEN).to_vec();
                h[3] = 1;
                h
            },
        ] {
            let mut p = Parser::new();
            p.push(&bad);
            assert!(p.take().is_err(), "{bad:?}");
        }
        let mut p = Parser::new();
        p.push(b"PD");
        assert_eq!(p.take(), Ok(None), "a header in pieces waits");
    }
}
