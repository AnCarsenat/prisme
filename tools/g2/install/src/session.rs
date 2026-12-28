//! The computer's side of install and uninstall: the conversation with `pr1sme-nandinstall`
//! ([`Session`]) and the checks around the one write step ([`check_info`], [`precheck`],
//! [`write_plan`], [`postcheck`]).
//!
//! 1. `HELLO`: the tool, its window (must be 0..3), the geometry.
//! 2. `RAW 0 4`: blocks 0..3 as they are now, classified ([`crate::classify`]):
//!    - install: all four must be the backup's (the boot area exactly as backed up);
//!    - uninstall: each must be the backup's, the install image, an install of ours from this
//!      backup or erased, and at least one recognised (the backup is this calculator's); unknown
//!      contents, or nothing recognised, only with `--allow-unknown`.
//! 3. (`install.sh` / `uninstall.sh`: the owner types `INSTALL LOADER` / `UNINSTALL LOADER`.)
//! 4. `BEGIN` with the blocks to write, descending (install: 3 2 1 0; uninstall: those that
//!    differ from the backup), then `WRITE` per block; the first failure stops.
//! 5. Independently of what the calculator concluded: `HASH 0 4` and `RAW` of every block
//!    written, compared on this computer with what was meant.

use std::io;
use std::time::{Duration, Instant};

use prisme_g2_backup::link::{FrameReader, Link, RecvError};
use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{kv, parse_kv, statuses, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_nandinstall::proto::Request;
use prisme_g2_nandinstall::serve::hash_of;
use prisme_g2_nandinstall::window::{READABLE_BLOCKS, WINDOW_FIRST, WINDOW_LAST};

use crate::classify::{classify, State};
use crate::fcb::HpFcb;

/// What the owner types before an install.
pub const CONFIRM_INSTALL: &str = "INSTALL LOADER";
/// What the owner types before an uninstall.
pub const CONFIRM_UNINSTALL: &str = "UNINSTALL LOADER";

/// `key=value` pairs.
pub type Pairs = Vec<(String, String)>;

/// A conversation with the calculator's install tool.
pub struct Session<'a, L: Link + ?Sized> {
    l: &'a mut L,
    r: FrameReader,
    pub timeout: Duration,
}

impl<'a, L: Link + ?Sized> Session<'a, L> {
    pub fn new(l: &'a mut L) -> Self {
        Session { l, r: FrameReader::default(), timeout: Duration::from_secs(60) }
    }

    fn send(&mut self, req: &Request) -> io::Result<()> {
        self.l.write_all(req.line().as_bytes())?;
        self.l.flush()
    }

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
            self.send(&Request::Hello).map_err(|e| e.to_string())?;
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
        Err("the calculator's install tool does not answer HELLO on the data port".into())
    }

    fn range(&mut self, req: Request, first: u32, count: u32, kind: Kind) -> Result<Vec<Frame>, String> {
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(&req).map_err(|e| e.to_string())?;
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

    /// SHA-256 (hex) of blocks `first..first+count` read raw now (`unreadable` on a read error).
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

    /// Block `block` read raw now, and its per-page statuses.
    pub fn raw(&mut self, geo: &Geometry, block: u32) -> Result<(Vec<u8>, Vec<i32>), String> {
        let frames = self.range(Request::Raw(block, 1), block, 1, Kind::Raw)?;
        let p = &frames[0].payload;
        if p.len() != geo.raw_block() + 4 * geo.pages_per_block() as usize {
            return Err(format!("the raw block has {} bytes", p.len()));
        }
        Ok((p[..geo.raw_block()].to_vec(), statuses(&p[geo.raw_block()..])))
    }

    /// Declares the plan.
    pub fn begin(&mut self, blocks: &[u32]) -> Result<(), String> {
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(&Request::Begin(blocks.to_vec())).map_err(|e| e.to_string())?;
        let f = self.next(Duration::from_secs(10))?;
        match f.kind {
            Kind::Info if kv(&parse_kv(&f.payload), "plan").is_some() => Ok(()),
            Kind::Error => Err(format!("the calculator refused the plan: {}", String::from_utf8_lossy(&f.payload))),
            k => Err(format!("unexpected {k:?} frame instead of the plan")),
        }
    }

    /// One write: `WRITE block sha256`, the calculator's `ready=1`, the image, its result.
    pub fn write(&mut self, block: u32, image: &[u8]) -> Result<Pairs, String> {
        let h = sha256(image);
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(&Request::Write(block, h)).map_err(|e| e.to_string())?;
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

/// The calculator's tool, window and geometry are the install kit's.
pub fn check_info(info: &Pairs, geo: &Geometry) -> Result<(), String> {
    let get = |k: &str| kv(info, k).unwrap_or("");
    if get("tool") != "pr1sme-nandinstall" {
        return Err(format!(
            "the data port answers as {:?}, not pr1sme-nandinstall (is it the install kit?)",
            get("tool")
        ));
    }
    if get("window_first") != WINDOW_FIRST.to_string() || get("window_last") != WINDOW_LAST.to_string() {
        return Err(format!(
            "the calculator's write window is blocks {}..{}, not {WINDOW_FIRST}..{WINDOW_LAST}",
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
    Ok(())
}

/// Install or uninstall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall { allow_unknown: bool },
}

/// Classifies blocks 0..3 as read now (`now`, raw) and decides the plan: the blocks to write,
/// descending. `Err`: do not write (the text says why).
pub fn precheck(
    mode: Mode,
    now: &[Vec<u8>],
    backup: &[Vec<u8>],
    images: Option<&[Vec<u8>]>,
    hp: &HpFcb,
) -> Result<(Vec<u32>, String), String> {
    let mut s = String::new();
    let mut states = Vec::new();
    for b in 0..READABLE_BLOCKS as usize {
        let st = classify(b as u32, &now[b], &backup[b], images.map(|i| i[b].as_slice()), hp);
        s.push_str(&format!("  block {b}: {}\n", st.name()));
        states.push(st);
    }
    match mode {
        Mode::Install => {
            if let Some(b) = states.iter().position(|s| *s != State::Backup) {
                return Err(format!(
                    "{s}block {b} is not the backup's: the install needs the boot area exactly as backed up. Nothing \
                     was written. (After an interrupted install: uninstall first. Otherwise take a new backup.)"
                ));
            }
            Ok((vec![3, 2, 1, 0], s))
        }
        Mode::Uninstall { allow_unknown } => {
            // At least one block recognised proves the backup is this calculator's; without one
            // (all erased or unknown: an accident) the owner must say so (--allow-unknown).
            let known = states.iter().any(|s| matches!(s, State::Backup | State::Installed | State::Ours(_)));
            if !known && !allow_unknown {
                return Err(format!(
                    "{s}no block of 0..3 is this backup's or an install of ours from it: is it this calculator's \
                     backup? Nothing was written. If you are sure it is (e.g. the four blocks were erased), run \
                     again with --allow-unknown."
                ));
            }
            if states.contains(&State::Unknown) && !allow_unknown {
                return Err(format!(
                    "{s}a block holds something unknown. Nothing was written. If you are sure this is this \
                     calculator's backup, run again with --allow-unknown."
                ));
            }
            let plan: Vec<u32> = (0..READABLE_BLOCKS).rev().filter(|b| states[*b as usize] != State::Backup).collect();
            Ok((plan, s))
        }
    }
}

/// Writes the plan, block by block (stopping at the first failure, or after `stop_after`
/// blocks: a test aid that simulates an interruption). Returns (every block written and
/// verified by the calculator, the blocks written, a text, the log lines).
pub fn write_plan<L: Link + ?Sized>(
    s: &mut Session<'_, L>,
    plan: &[u32],
    targets: &[Vec<u8>],
    stop_after: Option<usize>,
) -> (bool, Vec<u32>, String, String) {
    let mut text = String::new();
    let mut log = String::new();
    if let Err(e) = s.begin(plan) {
        return (false, vec![], format!("  FAIL  {e}\n"), format!("BEGIN refused: {e}\n"));
    }
    let mut written = Vec::new();
    for (i, &b) in plan.iter().enumerate() {
        if stop_after == Some(i) {
            text.push_str(&format!("  stop  stopped before block {b} (--stop-after {i}: a simulated interruption)\n"));
            return (false, written, text, log);
        }
        let t = Instant::now();
        match s.write(b, &targets[b as usize]) {
            Ok(r) => {
                log.push_str(&format!("\n== block {b} ({:.1} s)\n", t.elapsed().as_secs_f64()));
                for (k, v) in &r {
                    log.push_str(&format!("{k}={v}\n"));
                }
                let ok = kv(&r, "result") == Some("ok");
                text.push_str(&format!(
                    "  {}  block {b}: erase {}, read erased {}, {} pages programmed, {} left erased, read back = image: {}, other blocks unchanged: {}\n",
                    if ok { "ok  " } else { "FAIL" },
                    kv(&r, "erase").unwrap_or("?"),
                    kv(&r, "erase_verified").unwrap_or("?"),
                    kv(&r, "pages_programmed").unwrap_or("?"),
                    kv(&r, "pages_skipped").unwrap_or("?"),
                    kv(&r, "readback_match").unwrap_or("?"),
                    kv(&r, "others_unchanged").unwrap_or("?"),
                ));
                written.push(b);
                if !ok {
                    text.push_str(&format!(
                        "  FAIL  block {b}: {} ({}); the blocks after it were NOT touched\n",
                        kv(&r, "failed_step").unwrap_or("?"),
                        kv(&r, "detail").unwrap_or("?")
                    ));
                    return (false, written, text, log);
                }
            }
            Err(e) => {
                text.push_str(&format!("  FAIL  block {b}: {e}\n"));
                log.push_str(&format!("\nblock {b}: {e}\n"));
                return (false, written, text, log);
            }
        }
    }
    (true, written, text, log)
}

/// After the writes, on this computer: blocks 0..3 hashed again, every written block read back
/// raw, each compared with what it should hold (`targets` for the written blocks, `others` for
/// the rest). Returns (all good, text).
pub fn postcheck<L: Link + ?Sized>(
    s: &mut Session<'_, L>,
    geo: &Geometry,
    written: &[u32],
    targets: &[Vec<u8>],
    others: &[Vec<u8>],
) -> (bool, String) {
    let mut ok = true;
    let mut text = String::new();
    let mut line = |good: bool, t: String| {
        ok &= good;
        text.push_str(&format!("  {}  {t}\n", if good { "ok  " } else { "FAIL" }));
    };
    match s.hashes(0, READABLE_BLOCKS) {
        Ok(h) => {
            for b in 0..READABLE_BLOCKS as usize {
                let want = if written.contains(&(b as u32)) { &targets[b] } else { &others[b] };
                let w = hex(&sha256(want));
                line(
                    h[b] == w,
                    format!("block {b} read again: {}", if h[b] == w { "as expected" } else { "DIFFERENT" }),
                );
            }
        }
        Err(e) => line(false, format!("reading the hashes again: {e}")),
    }
    for &b in written {
        match s.raw(geo, b) {
            Ok((raw, st)) => {
                let same = st.iter().all(|x| *x == 0) && raw == targets[b as usize];
                line(
                    same,
                    format!(
                        "block {b} read back raw and compared byte for byte on this computer: {}",
                        if same { "identical" } else { "DIFFERENT" }
                    ),
                );
            }
            Err(e) => line(false, format!("block {b} read back: {e}")),
        }
    }
    (ok, text)
}
