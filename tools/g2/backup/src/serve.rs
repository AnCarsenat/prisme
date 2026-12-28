//! The calculator's side: answer the computer's requests ([`crate::proto`]) by reading the NAND.
//! It only reads: [`Nand`] has no write method, and the requests are only `HELLO`, `RAW`,
//! `HASH`, `ECC` and `STOP`.

use std::io;
use std::time::Duration;

use crate::link::{LineReader, Link};
use crate::nand::{Geometry, Nand};
use crate::proto::{self, EccPage, Frame, Kind, Request};
use crate::sha256::{hex, sha256, Sha256};

/// The reader.
pub struct Server<N: Nand> {
    nand: N,
    geo: Geometry,
    extra_info: String,
    /// SHA-256 of the last `RAW` read of each block: `HASH` compares with it.
    earlier: Vec<Option<[u8; 32]>>,
    /// Progress lines (to the console), every this many blocks; 0: none.
    pub progress_every: u32,
}

/// What one range sent.
struct Range {
    sent: u32,
    aborted: bool,
    image: Sha256,
    read_errors: u32,
    bad: u32,
}

impl<N: Nand> Server<N> {
    /// A reader of `nand`; `extra_info` (`key=value` lines) goes into the `Info` frame.
    pub fn new(nand: N, extra_info: String) -> Self {
        let geo = nand.geometry();
        Server { nand, geo, extra_info, earlier: vec![None; geo.blocks() as usize], progress_every: 0 }
    }

    /// The `Info` text.
    pub fn info(&mut self) -> String {
        let g = self.geo;
        let mut bad = Vec::new();
        let mut unknown = Vec::new();
        for b in 0..g.blocks() {
            match self.nand.is_bad(b) {
                Ok(true) => bad.push(b.to_string()),
                Ok(false) => {}
                Err(e) => unknown.push(format!("{b}:{e}")),
            }
        }
        let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(",") };
        let mut s = format!(
            "tool=pr1sme-nanddump\nversion={}\nprotocol={}\nsize={}\nerasesize={}\nwritesize={}\noobsize={}\n\
             pages_per_block={}\nblocks={}\nbad_blocks={}\nbad_block_errors={}\n",
            env!("CARGO_PKG_VERSION"),
            proto::VERSION,
            g.size,
            g.erasesize,
            g.writesize,
            g.oobsize,
            g.pages_per_block(),
            g.blocks(),
            list(&bad),
            list(&unknown)
        );
        s.push_str(&self.extra_info);
        s
    }

    /// Answer requests until the computer closes the port (`Ok`) or it fails (`Err`).
    pub fn serve<L: Link + ?Sized>(&mut self, l: &mut L) -> io::Result<()> {
        let mut lines = LineReader::default();
        loop {
            let line = match lines.next(l, Duration::from_secs(3600)) {
                Ok(Some(s)) => s,
                Ok(None) => continue,
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(e) => return Err(e),
            };
            match Request::parse(&line) {
                Some(Request::Hello) => {
                    let info = self.info();
                    send(l, Kind::Info, 0, 0, info.into_bytes())?;
                }
                Some(Request::Stop) => {} // no range running: nothing to stop
                Some(r @ (Request::Raw(a, n) | Request::Hash(a, n) | Request::Ecc(a, n))) => {
                    let end = u64::from(a) + u64::from(n);
                    if n == 0 || end > u64::from(self.geo.blocks()) {
                        let msg = format!("{} out of range: the chip has {} blocks", line, self.geo.blocks());
                        send(l, Kind::Error, 0, 0, msg.into_bytes())?;
                        continue;
                    }
                    let range = self.range(l, &mut lines, r, a, n)?;
                    let end = format!(
                        "request={}\nblocks={}\naborted={}\nsha256={}\nread_errors={}\nbad={}\n",
                        r.line().trim_end(),
                        range.sent,
                        u8::from(range.aborted),
                        hex(&range.image.finish()),
                        range.read_errors,
                        range.bad
                    );
                    send(l, Kind::End, 0, 0, end.into_bytes())?;
                }
                None => {
                    let shown: String = line.chars().take(40).collect();
                    send(l, Kind::Error, 0, 0, format!("unknown request {shown:?}").into_bytes())?;
                }
            }
        }
    }

    fn range<L: Link + ?Sized>(
        &mut self,
        l: &mut L,
        lines: &mut LineReader,
        req: Request,
        first: u32,
        count: u32,
    ) -> io::Result<Range> {
        let g = self.geo;
        let ppb = g.pages_per_block();
        let mut r = Range { sent: 0, aborted: false, image: Sha256::new(), read_errors: 0, bad: 0 };
        for block in first..first + count {
            // A STOP between two blocks ends the range; so does a new request (answered next).
            // Anything else (noise) is ignored.
            if let Some(s) = lines.next(l, Duration::ZERO)? {
                match Request::parse(&s) {
                    Some(Request::Stop) => {
                        r.aborted = true;
                        break;
                    }
                    Some(_) => {
                        lines.unread(s);
                        r.aborted = true;
                        break;
                    }
                    None => {}
                }
            }
            let bad = self.nand.is_bad(block).unwrap_or(false);
            let mut flags = if bad { proto::FLAG_BAD } else { 0 };
            r.bad += u32::from(bad);
            let first_page = block * ppb;
            let (kind, payload) = match req {
                Request::Raw(..) | Request::Hash(..) => {
                    let rp = g.raw_page();
                    let mut data = vec![0u8; g.raw_block()];
                    let mut status = Vec::with_capacity(ppb as usize * 4);
                    for p in 0..ppb {
                        let out = &mut data[p as usize * rp..(p as usize + 1) * rp];
                        let st = match self.nand.read_raw(first_page + p, out) {
                            Ok(()) => 0,
                            Err(e) => {
                                out.fill(0);
                                e
                            }
                        };
                        if st != 0 {
                            flags |= proto::FLAG_READ_ERROR;
                            r.read_errors += 1;
                        }
                        status.extend_from_slice(&st.to_le_bytes());
                    }
                    r.image.update(&data);
                    let h = sha256(&data);
                    if let Request::Raw(..) = req {
                        self.earlier[block as usize] = Some(h);
                        data.extend_from_slice(&status);
                        (Kind::Raw, data)
                    } else {
                        match self.earlier[block as usize] {
                            Some(e) if e != h => flags |= proto::FLAG_DIFFERS,
                            Some(_) => {}
                            None => flags |= proto::FLAG_NO_EARLIER,
                        }
                        let mut p = h.to_vec();
                        p.extend_from_slice(&status);
                        (Kind::Hash, p)
                    }
                }
                Request::Ecc(..) => {
                    let ws = g.writesize as usize;
                    let mut data = vec![0u8; ws * ppb as usize];
                    let mut stats = Vec::with_capacity(ppb as usize * EccPage::SIZE);
                    for p in 0..ppb {
                        let e = self.nand.read_ecc(first_page + p, &mut data[p as usize * ws..(p as usize + 1) * ws]);
                        // EUCLEAN (corrected) and EBADMSG (not correctable) still give data;
                        // anything else is a failed read.
                        if e.status != 0 && e.status != libc::EUCLEAN && e.status != libc::EBADMSG {
                            flags |= proto::FLAG_READ_ERROR;
                            r.read_errors += 1;
                        }
                        e.put(&mut stats);
                    }
                    r.image.update(&data);
                    data.extend_from_slice(&stats);
                    (Kind::Ecc, data)
                }
                Request::Hello | Request::Stop => unreachable!("not a range"),
            };
            send(l, kind, flags, block, payload)?;
            r.sent += 1;
            if self.progress_every > 0 && (block + 1) % self.progress_every == 0 {
                eprintln!("pr1sme-nanddump: {} block {} of {}", req.line().trim_end(), block + 1, g.blocks());
            }
        }
        Ok(r)
    }
}

fn send<L: Link + ?Sized>(l: &mut L, kind: Kind, flags: u8, block: u32, payload: Vec<u8>) -> io::Result<()> {
    l.write_all(&Frame { kind, flags, block, payload }.encode())?;
    l.flush()
}
