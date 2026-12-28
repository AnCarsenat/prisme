//! The computer's side of the restore: talk to `pr1sme-nandrestore`, check what it reports
//! against the backup at every step, and write the summary.
//!
//! 1. [`Session::hello`]: the tool, its window (must be block 3), the geometry, and the SHA-256
//!    of blocks 0..3 as the calculator reads them **now**. [`check_before`] refuses to go on
//!    unless all four equal the backup's (the chip's boot area is still exactly as backed up:
//!    a restore proof on anything else would prove nothing, and might hide a change).
//! 2. (`restore.sh`: the owner types `WRITE BLOCK 3`.)
//! 3. [`Session::restore`]: `RESTORE 3 <sha256>`, the calculator's `ready=1`, the image frame,
//!    the calculator's result.
//! 4. Independently of what the calculator concluded: [`Session::hashes`] of blocks 0..3 again
//!    and [`Session::raw`] of block 3, compared on this computer with the backup.

use std::io;
use std::time::{Duration, Instant};

use prisme_g2_backup::link::{FrameReader, Link, RecvError};
use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{kv, parse_kv, statuses, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};

use crate::backup::Extracted;
use crate::proto::Request;
use crate::serve::hash_of;
use crate::window::{READABLE_BLOCKS, WINDOW_BLOCK};

/// The exact words the owner types before the write.
pub const CONFIRMATION: &str = "WRITE BLOCK 3";

/// A conversation with the calculator's restore tool.
pub struct Session<'a, L: Link + ?Sized> {
    l: &'a mut L,
    r: FrameReader,
    /// Longest wait for an answer.
    pub timeout: Duration,
}

/// `key=value` pairs.
pub type Pairs = Vec<(String, String)>;

impl<'a, L: Link + ?Sized> Session<'a, L> {
    /// A session on `l`.
    pub fn new(l: &'a mut L) -> Self {
        Session { l, r: FrameReader::default(), timeout: Duration::from_secs(60) }
    }

    fn send(&mut self, req: Request) -> io::Result<()> {
        self.l.write_all(req.line().as_bytes())?;
        self.l.flush()
    }

    /// The next frame that is not the tool's answer to line noise.
    fn next(&mut self, timeout: Duration) -> Result<Frame, String> {
        loop {
            match self.r.next(self.l, timeout) {
                Ok(f) if f.kind == Kind::Error && f.payload.starts_with(b"unknown request") => continue,
                Ok(f) => return Ok(f),
                Err(RecvError::Timeout) => return Err("the calculator did not answer in time".into()),
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// `HELLO`, asked again a few times if the port is noisy or the tool not yet up.
    pub fn hello(&mut self) -> Result<Pairs, String> {
        for _ in 0..10 {
            self.r.drain(self.l, Duration::from_millis(500)).map_err(|e| e.to_string())?;
            self.send(Request::Hello).map_err(|e| e.to_string())?;
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                match self.r.next(self.l, Duration::from_secs(5)) {
                    Ok(f) if f.kind == Kind::Info => return Ok(parse_kv(&f.payload)),
                    Ok(_) => continue,
                    Err(RecvError::Io(e)) => return Err(e.to_string()),
                    Err(_) => break,
                }
            }
        }
        Err("the calculator's restore tool does not answer HELLO on the data port".into())
    }

    fn range(&mut self, req: Request, first: u32, count: u32, kind: Kind) -> Result<Vec<Frame>, String> {
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(req).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        loop {
            let f = self.next(self.timeout)?;
            match f.kind {
                k if k == kind && f.block == first + out.len() as u32 => out.push(f),
                Kind::End if out.len() == count as usize => return Ok(out),
                Kind::Error => return Err(format!("the calculator refused: {}", String::from_utf8_lossy(&f.payload))),
                _ => return Err(format!("unexpected {:?} frame for block {}", f.kind, f.block)),
            }
        }
    }

    /// SHA-256 (hex) of blocks `first..first+count` read raw on the calculator now; a block with
    /// a read error gives `unreadable`.
    pub fn hashes(&mut self, first: u32, count: u32) -> Result<Vec<String>, String> {
        let frames = self.range(Request::Hash(first, count), first, count, Kind::Hash)?;
        Ok(frames
            .iter()
            .map(|f| {
                if statuses(&f.payload[32.min(f.payload.len())..]).iter().any(|s| *s != 0) {
                    "unreadable".to_string()
                } else {
                    hash_of(f)
                }
            })
            .collect())
    }

    /// Block `block` read raw on the calculator now (`raw_block()` bytes), and its per-page
    /// statuses.
    pub fn raw(&mut self, geo: &Geometry, block: u32) -> Result<(Vec<u8>, Vec<i32>), String> {
        let frames = self.range(Request::Raw(block, 1), block, 1, Kind::Raw)?;
        let p = &frames[0].payload;
        if p.len() != geo.raw_block() + 4 * geo.pages_per_block() as usize {
            return Err(format!("the raw block has {} bytes", p.len()));
        }
        Ok((p[..geo.raw_block()].to_vec(), statuses(&p[geo.raw_block()..])))
    }

    /// The write: `RESTORE block sha256`, the image, the calculator's result (`End` pairs).
    pub fn restore(&mut self, block: u32, image: &[u8]) -> Result<Pairs, String> {
        let h = sha256(image);
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(Request::Restore(block, h)).map_err(|e| e.to_string())?;
        let ready = self.next(Duration::from_secs(10))?;
        match ready.kind {
            Kind::Info if kv(&parse_kv(&ready.payload), "ready") == Some("1") => {}
            Kind::Error => return Err(format!("the calculator refused: {}", String::from_utf8_lossy(&ready.payload))),
            k => return Err(format!("unexpected {k:?} frame instead of ready=1; nothing was sent")),
        }
        let frame = Frame { kind: Kind::Raw, flags: 0, block, payload: image.to_vec() };
        self.l.write_all(&frame.encode()).map_err(|e| e.to_string())?;
        self.l.flush().map_err(|e| e.to_string())?;
        let end = self.next(Duration::from_secs(120))?;
        match end.kind {
            Kind::End => Ok(parse_kv(&end.payload)),
            Kind::Error => Err(format!("the calculator refused: {}", String::from_utf8_lossy(&end.payload))),
            k => Err(format!("unexpected {k:?} frame instead of the result")),
        }
    }
}

/// Before the write: the calculator's tool, window and geometry are as expected, and blocks
/// 0..3 read now exactly as in the backup. `Err`: do not write.
pub fn check_before(info: &Pairs, backup: &Extracted, geo: &Geometry) -> Result<String, String> {
    let get = |k: &str| kv(info, k).unwrap_or("");
    if get("tool") != "pr1sme-nandrestore" {
        return Err(format!(
            "the data port answers as {:?}, not pr1sme-nandrestore (is it the restore kit?)",
            get("tool")
        ));
    }
    let w = WINDOW_BLOCK.to_string();
    if get("window_first") != w || get("window_last") != w {
        return Err(format!(
            "the calculator's write window is blocks {}..{}, not {WINDOW_BLOCK}..{WINDOW_BLOCK}",
            get("window_first"),
            get("window_last")
        ));
    }
    let n = |k: &str| get(k).parse::<u64>().ok();
    if n("size") != Some(geo.size)
        || n("erasesize") != Some(u64::from(geo.erasesize))
        || n("writesize") != Some(u64::from(geo.writesize))
        || n("oobsize") != Some(u64::from(geo.oobsize))
    {
        return Err(format!(
            "the calculator's NAND is size={} erasesize={} writesize={} oobsize={}, not the backup's geometry",
            get("size"),
            get("erasesize"),
            get("writesize"),
            get("oobsize")
        ));
    }
    let mut s = String::new();
    let mut differ = Vec::new();
    for r in &backup.fcb_records {
        let now = get(&format!("block{}_sha256", r.block));
        let same = now == r.sha256.0;
        s.push_str(&format!(
            "  block {}: now {}  backup {}  {}\n",
            r.block,
            short(now),
            short(&r.sha256.0),
            if same { "same" } else { "DIFFERENT" }
        ));
        if !same {
            differ.push(r.block);
        }
    }
    if backup.fcb_records.len() != READABLE_BLOCKS as usize {
        return Err("the backup's records of blocks 0..3 are incomplete".into());
    }
    if !differ.is_empty() {
        return Err(format!(
            "{s}blocks {differ:?} read differently from the backup: the calculator's boot area changed since the backup \
             (or the backup is another calculator's). Not writing. Take a new backup first."
        ));
    }
    Ok(s)
}

fn short(h: &str) -> String {
    if h.len() > 16 {
        format!("{}…", &h[..16])
    } else {
        h.to_string()
    }
}

/// After the write, on this computer: the calculator's report, its hashes of blocks 0..3 read
/// again, and block 3 read back raw, each against the backup. Returns (all good, summary).
pub fn check_after(
    report: &[(String, String)],
    hashes_after: &[String],
    readback: &[u8],
    readback_status: &[i32],
    backup: &Extracted,
) -> (bool, String) {
    let get = |k: &str| kv(report, k).unwrap_or("?");
    let mut ok = true;
    let mut s = String::new();
    let mut line = |good: bool, text: String| {
        ok &= good;
        s.push_str(&format!("  {}  {text}\n", if good { "ok  " } else { "FAIL" }));
    };
    line(
        get("result") == "ok",
        format!("the calculator's result: {} (failed step: {})", get("result"), get("failed_step")),
    );
    line(
        get("erase") == "ok" && get("erase_verified") == "yes",
        format!("erase of block {WINDOW_BLOCK}: {}, reads erased: {}", get("erase"), get("erase_verified")),
    );
    line(
        get("pages_programmed").parse::<u32>().is_ok(),
        format!("pages programmed: {}, left erased (all 0xFF): {}", get("pages_programmed"), get("pages_skipped")),
    );
    line(
        get("readback_sha256") == backup.sha256,
        format!(
            "read-back SHA-256 (calculator) = backup's: {} ({})",
            get("readback_match"),
            short(get("readback_sha256"))
        ),
    );
    let local = hex(&sha256(readback));
    let clean = readback_status.iter().all(|s| *s == 0);
    line(
        clean && readback == backup.image.as_slice(),
        format!(
            "block {WINDOW_BLOCK} read back again and compared byte for byte on this computer: {}",
            if clean && readback == backup.image.as_slice() {
                "identical".to_string()
            } else {
                format!("DIFFERENT ({})", short(&local))
            }
        ),
    );
    line(
        get("blocks_0_2_unchanged") == "yes",
        format!("blocks 0..2 unchanged (calculator, before/after): {}", get("blocks_0_2_unchanged")),
    );
    let same: Vec<bool> = backup.fcb_records.iter().zip(hashes_after).map(|(r, h)| *h == r.sha256.0).collect();
    line(
        same.len() == READABLE_BLOCKS as usize && same.iter().all(|x| *x),
        format!(
            "blocks 0..3 read again = backup: {}",
            same.iter()
                .enumerate()
                .map(|(b, x)| format!("{b}:{}", if *x { "same" } else { "DIFFERENT" }))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    );
    (ok, s)
}
