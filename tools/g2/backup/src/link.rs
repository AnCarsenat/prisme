//! Reading and writing the data port with time limits (`poll(2)`): a USB serial port on both
//! sides, a socket in tests and in the QEMU test.

use std::io::{self, Read, Write};
use std::os::unix::io::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

use crate::proto::{self, Frame, FrameError, HEADER, MAGIC, MAX_LINE, TRAILER};

/// A byte stream with a file descriptor.
pub trait Link: Read + Write + AsRawFd {}
impl<T: Read + Write + AsRawFd> Link for T {}

/// Wait until `fd` has something to read, at most `timeout`. `Ok(false)`: nothing came.
pub fn readable(fd: RawFd, timeout: Duration) -> io::Result<bool> {
    let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    loop {
        // SAFETY: one valid pollfd, its count is 1.
        let r = unsafe { libc::poll(&mut p, 1, ms) };
        if r < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        return Ok(r > 0);
    }
}

/// Read what is there (after waiting at most `timeout`) into `buf`. `Ok(0)` with `timeout`
/// elapsed: nothing came; end of stream: `UnexpectedEof`.
pub fn read_some<L: Link + ?Sized>(l: &mut L, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
    if !readable(l.as_raw_fd(), timeout)? {
        return Ok(0);
    }
    match l.read(buf) {
        Ok(0) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the data port closed")),
        Ok(n) => Ok(n),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::Interrupted => Ok(0),
        Err(e) => Err(e),
    }
}

/// Request lines, as the calculator reads them: bytes up to a newline or carriage return;
/// over-long lines and non-ASCII bytes make the line invalid (it is then answered as unknown).
#[derive(Default)]
pub struct LineReader {
    buf: Vec<u8>,
    lines: std::collections::VecDeque<String>,
}

impl LineReader {
    /// Put a line back: it is the next one returned.
    pub fn unread(&mut self, line: String) {
        self.lines.push_front(line);
    }

    /// The next line, waiting at most `timeout` for more bytes.
    pub fn next<L: Link + ?Sized>(&mut self, l: &mut L, timeout: Duration) -> io::Result<Option<String>> {
        if let Some(s) = self.lines.pop_front() {
            return Ok(Some(s));
        }
        let mut chunk = [0u8; 256];
        let n = read_some(l, &mut chunk, timeout)?;
        for &b in &chunk[..n] {
            if b == b'\n' || b == b'\r' {
                if !self.buf.is_empty() {
                    let s = if self.buf.len() <= MAX_LINE && self.buf.iter().all(|c| c.is_ascii_graphic() || *c == b' ')
                    {
                        String::from_utf8_lossy(&self.buf).into_owned()
                    } else {
                        "?".to_string()
                    };
                    self.lines.push_back(s);
                    self.buf.clear();
                }
            } else if self.buf.len() <= MAX_LINE {
                self.buf.push(b);
            }
        }
        Ok(self.lines.pop_front())
    }
}

/// Why no frame was received.
#[derive(Debug)]
pub enum RecvError {
    /// Nothing complete within the time limit.
    Timeout,
    /// A damaged frame (its bytes are dropped).
    Damaged(FrameError),
    /// The port failed or closed.
    Io(io::Error),
}

impl std::fmt::Display for RecvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecvError::Timeout => write!(f, "nothing received in time"),
            RecvError::Damaged(FrameError::BadHash) => write!(f, "a damaged frame (SHA-256 mismatch)"),
            RecvError::Damaged(FrameError::BadHeader) => write!(f, "a damaged frame header"),
            RecvError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// Frames, as the computer reads them: bytes before a frame's magic are skipped (and
/// counted), a damaged frame is reported and dropped.
#[derive(Default)]
pub struct FrameReader {
    buf: Vec<u8>,
    /// Bytes skipped looking for a frame (noise, an echo, the rest of a damaged frame).
    pub skipped: u64,
}

impl FrameReader {
    /// Drop everything buffered.
    pub fn clear(&mut self) {
        self.skipped += self.buf.len() as u64;
        self.buf.clear();
    }

    /// The next frame. `timeout`: the longest wait for more bytes.
    pub fn next<L: Link + ?Sized>(&mut self, l: &mut L, timeout: Duration) -> Result<Frame, RecvError> {
        loop {
            // Align on a magic.
            match find(&self.buf, &MAGIC) {
                Some(0) => {}
                Some(i) => {
                    self.skipped += i as u64;
                    self.buf.drain(..i);
                }
                None => {
                    let keep = self.buf.len().min(MAGIC.len() - 1);
                    let drop = self.buf.len() - keep;
                    self.skipped += drop as u64;
                    self.buf.drain(..drop);
                }
            }
            if self.buf.len() >= HEADER {
                let h: [u8; HEADER] = self.buf[..HEADER].try_into().expect("16 bytes");
                match proto::parse_header(&h) {
                    Err(_) => {
                        // Not a header after all: look for the next magic.
                        self.skipped += 1;
                        self.buf.drain(..1);
                        continue;
                    }
                    Ok(hd) => {
                        let total = HEADER + hd.len + TRAILER;
                        if self.buf.len() >= total {
                            let payload = self.buf[HEADER..HEADER + hd.len].to_vec();
                            let t: [u8; TRAILER] = self.buf[HEADER + hd.len..total].try_into().expect("32 bytes");
                            let r = proto::check_frame(&h, payload, &t);
                            match r {
                                Ok(f) => {
                                    self.buf.drain(..total);
                                    return Ok(f);
                                }
                                Err(e) => {
                                    self.clear();
                                    return Err(RecvError::Damaged(e));
                                }
                            }
                        }
                    }
                }
            }
            let mut chunk = vec![0u8; 64 * 1024];
            let deadline = Instant::now() + timeout;
            let n = loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match read_some(l, &mut chunk, left) {
                    Ok(0) if left.is_zero() => return Err(RecvError::Timeout),
                    Ok(0) => continue,
                    Ok(n) => break n,
                    Err(e) => return Err(RecvError::Io(e)),
                }
            };
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// Read and drop everything until the port has been quiet for `quiet`.
    pub fn drain<L: Link + ?Sized>(&mut self, l: &mut L, quiet: Duration) -> io::Result<()> {
        self.clear();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let n = read_some(l, &mut chunk, quiet)?;
            if n == 0 {
                return Ok(());
            }
            self.skipped += n as u64;
        }
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
