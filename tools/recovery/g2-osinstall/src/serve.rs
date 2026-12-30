//! The calculator's side: answer the computer's requests ([`crate::proto`]). Reads are limited
//! to the window's blocks (77..4095); the only writes are [`crate::plan::write_block`] inside the
//! declared plan, after a `WRITE` request and its image frame, or an `ERASE` request.

use std::io;
use std::time::Duration;

use prisme_g2_backup::link::{FrameReader, LineReader, Link, RecvError};
use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{self as bproto, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};

use crate::flash::BlockFlash;
use crate::plan::{write_block, Plan};
use crate::proto::{self, Request};
use crate::window::{block_in_window, WINDOW_FIRST, WINDOW_LAST};

/// How long the calculator waits for a block's image after `ready=1`.
pub const IMAGE_TIMEOUT: Duration = Duration::from_secs(60);

/// The Pr1sme install tool's server.
pub struct Server<F: BlockFlash> {
    flash: F,
    geo: Geometry,
    extra_info: String,
    plan: Option<Plan>,
}

fn send<L: Link + ?Sized>(l: &mut L, kind: Kind, flags: u8, block: u32, payload: Vec<u8>) -> io::Result<()> {
    l.write_all(&Frame { kind, flags, block, payload }.encode())?;
    l.flush()
}

impl<F: BlockFlash> Server<F> {
    /// A server on `flash`; `extra_info` (`key=value` lines) goes into the `Info` frame.
    pub fn new(flash: F, extra_info: String) -> Self {
        let geo = flash.geometry();
        Server { flash, geo, extra_info, plan: None }
    }

    /// The flash (tests look at it afterwards).
    pub fn flash(&self) -> &F {
        &self.flash
    }

    /// The `Info` text.
    pub fn info(&mut self) -> String {
        let g = self.geo;
        let mut s = format!(
            "tool=pr1sme-osinstall\nversion={}\nprotocol={}\nwindow_first={WINDOW_FIRST}\nwindow_last={WINDOW_LAST}\n\
             size={}\nerasesize={}\nwritesize={}\noobsize={}\npages_per_block={}\nblocks={}\n",
            env!("CARGO_PKG_VERSION"),
            proto::VERSION,
            g.size,
            g.erasesize,
            g.writesize,
            g.oobsize,
            g.pages_per_block(),
            g.blocks(),
        );
        let mut bad = Vec::new();
        let mut unknown = Vec::new();
        for b in WINDOW_FIRST..=WINDOW_LAST.min(g.blocks().saturating_sub(1)) {
            match self.flash.is_bad(b) {
                Ok(true) => bad.push(b.to_string()),
                Ok(false) => {}
                Err(e) => unknown.push(format!("{b}:errno{e}")),
            }
        }
        let l = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(",") };
        s.push_str(&format!("linux_bad_window={}\nlinux_bad_unknown={}\n", l(&bad), l(&unknown)));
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
                Some(r @ (Request::Hash(..) | Request::Raw(..))) => {
                    let (a, n, raw) = match r {
                        Request::Hash(a, n) => (a, n, false),
                        Request::Raw(a, n) => (a, n, true),
                        _ => unreachable!(),
                    };
                    let end = a.saturating_add(n.saturating_sub(1));
                    if n == 0 || !block_in_window(a) || !block_in_window(end) || end >= self.geo.blocks() {
                        let msg = format!("{line}: only blocks {WINDOW_FIRST}..{WINDOW_LAST} are read by this tool");
                        send(l, Kind::Error, 0, 0, msg.into_bytes())?;
                        continue;
                    }
                    self.range(l, raw, a, n)?;
                }
                Some(Request::Begin(a, b)) => {
                    // A new plan replaces any other, finished or not (an interrupted computer can
                    // start again at once). A refused plan leaves the old one as it was.
                    match Plan::new(a, b) {
                        Ok(p) => {
                            eprintln!("pr1sme-osinstall: plan {a}..{b}");
                            self.plan = Some(p);
                            send(l, Kind::Info, 0, 0, format!("plan={a}..{b}\n").into_bytes())?;
                        }
                        Err(r) => send(l, Kind::Error, 0, 0, format!("refused: {}", r.0).into_bytes())?,
                    }
                }
                Some(Request::Write(block, expect)) => {
                    if let Err(why) = self.allowed(block) {
                        send(l, Kind::Error, 0, 0, format!("refused: {why}; nothing written").into_bytes())?;
                        continue;
                    }
                    send(l, Kind::Info, 0, block, b"ready=1\n".to_vec())?;
                    let mut fr = FrameReader::default();
                    let frame = match fr.next(l, IMAGE_TIMEOUT) {
                        Ok(f) => f,
                        Err(RecvError::Io(e)) => return Err(e),
                        Err(e) => {
                            let msg = format!("refused: no valid image frame ({e}); nothing written");
                            send(l, Kind::Error, 0, 0, msg.into_bytes())?;
                            lines = LineReader::default();
                            continue;
                        }
                    };
                    if frame.kind != Kind::Raw || frame.block != block {
                        let msg = format!(
                            "refused: expected the image of block {block}, got a {:?} frame for block {}; nothing written",
                            frame.kind, frame.block
                        );
                        send(l, Kind::Error, 0, 0, msg.into_bytes())?;
                        lines = LineReader::default();
                        continue;
                    }
                    self.write(l, block, &frame.payload, &expect)?;
                    lines = LineReader::default();
                }
                Some(Request::Erase(block)) => {
                    if let Err(why) = self.allowed(block) {
                        send(l, Kind::Error, 0, 0, format!("refused: {why}; nothing erased").into_bytes())?;
                        continue;
                    }
                    let img = vec![0xFFu8; self.geo.raw_block()];
                    let h = sha256(&img);
                    self.write(l, block, &img, &h)?;
                }
                None => {
                    let shown: String = line.chars().take(40).collect();
                    send(l, Kind::Error, 0, 0, format!("unknown request {shown:?}").into_bytes())?;
                }
            }
        }
    }

    fn allowed(&self, block: u32) -> Result<(), String> {
        match self.plan.as_ref() {
            Some(p) => p.allows(block).map_err(|r| r.0),
            None => Err("no plan in progress (BEGIN first)".to_string()),
        }
    }

    fn write<L: Link + ?Sized>(&mut self, l: &mut L, block: u32, img: &[u8], expect: &[u8; 32]) -> io::Result<()> {
        let plan = self.plan.as_mut().expect("a plan: checked by allowed()");
        match write_block(&mut self.flash, plan, block, img, expect) {
            Ok(o) => {
                eprintln!(
                    "pr1sme-osinstall: block {block}: {} ({} pages programmed, {} left erased)",
                    if o.ok { "written and verified" } else { "FAILED" },
                    o.programmed,
                    o.skipped
                );
                send(l, Kind::End, 0, block, o.report().into_bytes())
            }
            Err(r) => send(l, Kind::Error, 0, 0, format!("refused: {}; nothing written", r.0).into_bytes()),
        }
    }

    fn range<L: Link + ?Sized>(&mut self, l: &mut L, raw: bool, first: u32, count: u32) -> io::Result<()> {
        let g = self.geo;
        let ppb = g.pages_per_block();
        let rp = g.raw_page();
        for block in first..first + count {
            let mut data = vec![0u8; g.raw_block()];
            let mut status = Vec::with_capacity(ppb as usize * 4);
            let mut flags = 0;
            for p in 0..ppb {
                let out = &mut data[p as usize * rp..(p as usize + 1) * rp];
                let st = match self.flash.read_raw(block * ppb + p, out) {
                    Ok(()) => 0,
                    Err(e) => {
                        out.fill(0);
                        flags |= bproto::FLAG_READ_ERROR;
                        e
                    }
                };
                status.extend_from_slice(&st.to_le_bytes());
            }
            let payload = if raw {
                data.extend_from_slice(&status);
                data
            } else {
                let mut p = sha256(&data).to_vec();
                p.extend_from_slice(&status);
                p
            };
            send(l, if raw { Kind::Raw } else { Kind::Hash }, flags, block, payload)?;
        }
        let req = if raw { Request::Raw(first, count) } else { Request::Hash(first, count) };
        let end = format!("request={}\nblocks={count}\n", req.line().trim_end());
        send(l, Kind::End, 0, 0, end.into_bytes())
    }
}

/// The SHA-256 (hex) of a `Hash` frame's payload.
pub fn hash_of(frame: &Frame) -> String {
    hex(&frame.payload[..32.min(frame.payload.len())])
}
