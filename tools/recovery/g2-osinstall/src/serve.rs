//! The calculator's side: answer the computer's requests ([`crate::proto`]). Reads are limited
//! to blocks 0..3; the only writes are [`crate::plan::write_block`] of the declared plan's next
//! block, after a `WRITE` request and its image frame.

use std::io;
use std::time::Duration;

use prisme_g2_backup::link::{FrameReader, LineReader, Link, RecvError};
use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{self as bproto, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};

use crate::flash::BlockFlash;
use crate::plan::{hash_block, write_block, Plan};
use crate::proto::{self, Request};
use crate::window::{READABLE_BLOCKS, WINDOW_FIRST, WINDOW_LAST};

/// How long the calculator waits for a block's image after `ready=1`.
pub const IMAGE_TIMEOUT: Duration = Duration::from_secs(60);

/// The install tool's server.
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
            "tool=pr1sme-nandinstall\nversion={}\nprotocol={}\nwindow_first={WINDOW_FIRST}\nwindow_last={WINDOW_LAST}\n\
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
        for b in 0..READABLE_BLOCKS {
            let h = hash_block(&mut self.flash, b).unwrap_or_else(|(p, e)| format!("unreadable(page {p}, errno {e})"));
            s.push_str(&format!("block{b}_sha256={h}\n"));
        }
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
                    let (a, n) = match r {
                        Request::Hash(a, n) | Request::Raw(a, n) => (a, n),
                        _ => unreachable!(),
                    };
                    if n == 0 || u64::from(a) + u64::from(n) > u64::from(READABLE_BLOCKS) {
                        let msg = format!("{line}: only blocks 0..{} are read by this tool", READABLE_BLOCKS - 1);
                        send(l, Kind::Error, 0, 0, msg.into_bytes())?;
                        continue;
                    }
                    self.range(l, matches!(r, Request::Raw(..)), a, n)?;
                }
                Some(Request::Begin(blocks)) => {
                    // A new plan replaces any other, finished or not: the computer that was
                    // interrupted in the middle of one (a crash, a cable) must be able to put the
                    // blocks back at once (uninstall), without restarting the kit. A refused plan
                    // leaves the old one as it was.
                    match Plan::new(&blocks) {
                        Ok(p) => {
                            let text = format!("plan={}\n", line.trim_start_matches("BEGIN").trim());
                            eprintln!("pr1sme-nandinstall: plan {:?}", p.blocks);
                            self.plan = Some(p);
                            send(l, Kind::Info, 0, 0, text.into_bytes())?;
                        }
                        Err(r) => send(l, Kind::Error, 0, 0, format!("refused: {}", r.0).into_bytes())?,
                    }
                }
                Some(Request::Write(block, expect)) => {
                    let next = self.plan.as_ref().and_then(Plan::next);
                    if next != Some(block) {
                        let msg = match next {
                            Some(b) => {
                                format!("refused: block {block} is not the plan's next block ({b}); nothing written")
                            }
                            None => {
                                format!("refused: no plan in progress for block {block} (BEGIN first); nothing written")
                            }
                        };
                        send(l, Kind::Error, 0, 0, msg.into_bytes())?;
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
                    eprintln!("pr1sme-nandinstall: writing block {block} ({} bytes)", frame.payload.len());
                    let plan = self.plan.as_mut().expect("a plan: checked above");
                    match write_block(&mut self.flash, plan, block, &frame.payload, &expect) {
                        Ok(o) => {
                            eprintln!(
                                "pr1sme-nandinstall: block {block}: {} ({} pages programmed, {} left erased)",
                                if o.ok { "written and verified" } else { "FAILED" },
                                o.programmed,
                                o.skipped
                            );
                            send(l, Kind::End, 0, block, o.report().into_bytes())?;
                        }
                        Err(r) => {
                            send(l, Kind::Error, 0, 0, format!("refused: {}; nothing written", r.0).into_bytes())?;
                        }
                    }
                    lines = LineReader::default();
                }
                None => {
                    let shown: String = line.chars().take(40).collect();
                    send(l, Kind::Error, 0, 0, format!("unknown request {shown:?}").into_bytes())?;
                }
            }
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
