//! The computer's side of the HP restore: what the calculator holds now, compared block by block
//! with the owner's backup, and the plan that puts the backup back.
//!
//! 1. `HELLO`: the tool, its window (must be 4..4095 of a chip the backup's size), Linux's bad
//!    blocks of the window.
//! 2. `HASH 4 n`: every block of the window, hashed raw on the calculator (only hashes come back:
//!    fast). Blocks 4..7 (the DBBT copies, written at the factory and by nothing since) must be the
//!    backup's: the backup is this calculator's (`--allow-unknown` otherwise).
//! 3. [`decide`]: per block, **bad** (Linux's flag in the backup, or on the calculator now: never
//!    written), **same** (it already holds the backup's bytes: skipped), **erase** (the backup's
//!    block is erased: `ERASE`, nothing sent), **write** (`WRITE` with the backup's raw block).
//!    The proof ([`Mode::Proof`]) rewrites a range whose blocks ALL already hold the backup's bytes
//!    (any other: refused, nothing written), so nothing visible changes.
//! 4. (`restore-hp.sh`: the owner types `RESTORE HP OS` / `PROVE RESTORE`.)
//! 5. `BEGIN first last`, then the blocks ascending; the first failure stops.
//! 6. Independently of what the calculator concluded: `HASH` of every block written again, compared
//!    here with the backup; for the full restore, the whole window hashed again: every good block
//!    must be the backup's.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};

use prisme_g2_backup::link::{FrameReader, Link, RecvError};
use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{kv, parse_kv, statuses, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_restore::backup::{parse_blocks_tsv, BlockRecord};

use crate::proto::Request;
use crate::serve::hash_of;
use crate::window::{WINDOW_FIRST, WINDOW_LAST};

/// What the owner types before a full restore.
pub const CONFIRM_RESTORE: &str = "RESTORE HP OS";
/// What the owner types before the proof.
pub const CONFIRM_PROOF: &str = "PROVE RESTORE";
/// The blocks that identify the calculator: the DBBT's four copies.
pub const IDENTITY: std::ops::RangeInclusive<u32> = 4..=7;

/// `key=value` pairs.
pub type Pairs = Vec<(String, String)>;

/// A full restore, or the proof on a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Restore,
    /// Rewrite blocks `first..=last`, all of which must already be the backup's.
    Proof(u32, u32),
}

/// The owner's backup, as the restore uses it.
#[derive(Debug, Clone)]
pub struct Backup {
    pub geo: Geometry,
    pub records: Vec<BlockRecord>,
    pub image: std::path::PathBuf,
}

impl Backup {
    /// Opens a backup folder: `blocks.tsv` (one line per block of `geo`) and `nand-raw.bin` (a
    /// whole raw chip). (`restore-hp.sh` checks `SHA256SUMS` first.)
    pub fn open(dir: &Path, geo: Geometry) -> Result<Backup, String> {
        let tsv = std::fs::read_to_string(dir.join("blocks.tsv"))
            .map_err(|e| format!("{}/blocks.tsv: {e}", dir.display()))?;
        let records = parse_blocks_tsv(&tsv)?;
        if records.len() != geo.blocks() as usize || records.iter().enumerate().any(|(i, r)| r.block != i as u32) {
            return Err(format!(
                "blocks.tsv has {} lines, not one per block of a {}-block chip",
                records.len(),
                geo.blocks()
            ));
        }
        let image = dir.join("nand-raw.bin");
        let len = std::fs::metadata(&image).map_err(|e| format!("{}: {e}", image.display()))?.len();
        if len != geo.raw_block() as u64 * u64::from(geo.blocks()) {
            return Err(format!("{}: {len} bytes, not a whole raw chip", image.display()));
        }
        Ok(Backup { geo, records, image })
    }

    /// The backup's hash of `block`, if both passes read it cleanly and agree.
    pub fn hash(&self, block: u32) -> Option<&str> {
        let r = &self.records[block as usize];
        (r.read_errors == (0, 0) && r.sha256.0 == r.sha256.1).then_some(r.sha256.0.as_str())
    }

    /// The block's raw bytes from `nand-raw.bin`, checked against its record.
    pub fn block(&self, block: u32) -> Result<Vec<u8>, String> {
        let mut f = File::open(&self.image).map_err(|e| format!("{}: {e}", self.image.display()))?;
        let mut buf = vec![0u8; self.geo.raw_block()];
        f.seek(SeekFrom::Start(u64::from(block) * self.geo.raw_block() as u64))
            .and_then(|_| f.read_exact(&mut buf))
            .map_err(|e| format!("{}: {e}", self.image.display()))?;
        let h = hex(&sha256(&buf));
        if Some(h.as_str()) != self.hash(block) {
            return Err(format!("block {block}: nand-raw.bin hashes to {h}, not the backup's record"));
        }
        Ok(buf)
    }
}

/// SHA-256 (hex) of an erased raw block of `geo`.
pub fn erased_hash(geo: &Geometry) -> String {
    hex(&sha256(&vec![0xFF; geo.raw_block()]))
}

/// What to do with one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Bad (in the backup or on the calculator): never written.
    Bad,
    /// Already the backup's: nothing.
    Same,
    /// The backup's block is erased: erase it.
    Erase,
    /// Write the backup's raw block.
    Write,
}

/// The plan: per block of the window (index `block - WINDOW_FIRST`), its action. `now` the
/// calculator's hashes of blocks `WINDOW_FIRST..` (`"unreadable"` when a page could not be read),
/// `bad_now` Linux's bad blocks on the calculator. `Err`: nothing may be written.
pub fn decide(
    mode: Mode,
    b: &Backup,
    now: &[String],
    bad_now: &[u32],
    allow_unknown: bool,
) -> Result<(Vec<(u32, Action)>, String), String> {
    let n = b.geo.blocks();
    if now.len() != (n - WINDOW_FIRST) as usize {
        return Err(format!("{} hashes from the calculator, {} blocks expected", now.len(), n - WINDOW_FIRST));
    }
    let ff = erased_hash(&b.geo);
    let mut text = String::new();
    let differ: Vec<u32> = IDENTITY.filter(|k| Some(now[(k - WINDOW_FIRST) as usize].as_str()) != b.hash(*k)).collect();
    if !differ.is_empty() && !allow_unknown {
        return Err(format!(
            "blocks {differ:?} (the DBBT's copies, written at the factory) differ from the backup's: is it this \
             calculator's backup? Nothing was written. (--allow-unknown if you are sure.)"
        ));
    }
    let (first, last) = match mode {
        Mode::Restore => (WINDOW_FIRST, n - 1),
        Mode::Proof(a, z) => {
            if a < WINDOW_FIRST || z >= n || a > z || z > WINDOW_LAST {
                return Err(format!("the proof's range {a}..{z} is not inside blocks {WINDOW_FIRST}..{}", n - 1));
            }
            (a, z)
        }
    };
    let mut plan = Vec::new();
    let mut unreadable = Vec::new();
    let mut not_same = Vec::new();
    for block in first..=last {
        let i = (block - WINDOW_FIRST) as usize;
        let rec = &b.records[block as usize];
        let act = if rec.bad || bad_now.contains(&block) {
            Action::Bad
        } else {
            let want = b.hash(block).ok_or_else(|| {
                format!("block {block}: the backup read it with errors or its two passes disagree: no copy to restore")
            })?;
            if now[i] == "unreadable" {
                unreadable.push(block);
            }
            if now[i] == want {
                if let Mode::Proof(..) = mode {
                    if want == ff {
                        Action::Erase
                    } else {
                        Action::Write
                    }
                } else {
                    Action::Same
                }
            } else {
                not_same.push(block);
                if want == ff {
                    Action::Erase
                } else {
                    Action::Write
                }
            }
        };
        plan.push((block, act));
    }
    if let Mode::Proof(..) = mode {
        if !not_same.is_empty() {
            return Err(format!(
                "the proof rewrites only blocks that already hold the backup's bytes; {} of {first}..{last} do not \
                 (first: {:?}): HP has written there since the backup. Nothing was written: choose another range",
                not_same.len(),
                &not_same[..not_same.len().min(8)]
            ));
        }
    }
    let count = |a: Action| plan.iter().filter(|(_, x)| *x == a).count();
    let bad: Vec<u32> = plan.iter().filter(|(_, a)| *a == Action::Bad).map(|(b, _)| *b).collect();
    match mode {
        Mode::Restore => text.push_str(&format!(
            "  blocks {first}..{last}: {} already the backup's (left alone), {} to erase (the backup's is erased), \
             {} to write, {} bad (never written: {bad:?})\n",
            count(Action::Same),
            count(Action::Erase),
            count(Action::Write),
            count(Action::Bad),
        )),
        // The proof rewrites blocks that are ALL already the backup's (checked above): say so, and
        // how (an erased one is erased again, a written one written again), not "0 already".
        Mode::Proof(..) => text.push_str(&format!(
            "  blocks {first}..{last}: ALL {} good blocks already hold the backup's bytes (checked on the calculator); \
             the proof rewrites them identically: {} erased again (erased in the backup and now), {} written again \
             (the same bytes); {} bad (never written: {bad:?})\n",
            count(Action::Erase) + count(Action::Write),
            count(Action::Erase),
            count(Action::Write),
            count(Action::Bad),
        )),
    }
    let new_bad: Vec<u32> =
        bad_now.iter().copied().filter(|k| (first..=last).contains(k) && !b.records[*k as usize].bad).collect();
    if !new_bad.is_empty() {
        let lost: Vec<u32> = new_bad.iter().copied().filter(|k| b.hash(*k) != Some(ff.as_str())).collect();
        text.push_str(&format!(
            "  NOTE  blocks {new_bad:?} went bad since the backup (skipped); the backup's data there cannot be \
             restored: {lost:?}\n"
        ));
    }
    if !unreadable.is_empty() {
        text.push_str(&format!("  NOTE  blocks with unreadable pages now (rewritten): {unreadable:?}\n"));
    }
    Ok((plan, text))
}

/// One line per block of the plan: its action, the calculator's SHA-256 now and the backup's (the
/// plan log, so every decision can be checked afterwards).
pub fn plan_listing(mode: Mode, b: &Backup, now: &[String], plan: &[(u32, Action)]) -> String {
    let ff = erased_hash(&b.geo);
    let mut out = String::from("block\taction\tnow_sha256\tbackup_sha256\tnow_erased\tbackup_erased\n");
    for (block, act) in plan {
        let n = &now[(block - WINDOW_FIRST) as usize];
        let w = b.hash(*block).unwrap_or("unusable");
        let name = match (mode, act) {
            (_, Action::Bad) => "bad",
            (_, Action::Same) => "same",
            (Mode::Proof(..), Action::Erase) => "same-erase-again",
            (Mode::Proof(..), Action::Write) => "same-write-again",
            (Mode::Restore, Action::Erase) => "erase",
            (Mode::Restore, Action::Write) => "write",
        };
        out.push_str(&format!("{block}\t{name}\t{n}\t{w}\t{}\t{}\n", u8::from(*n == ff), u8::from(w == ff)));
    }
    out
}

/// A conversation with `pr1sme-hprestore`.
pub struct Session<'a, L: Link + ?Sized> {
    l: &'a mut L,
    r: FrameReader,
    pub timeout: Duration,
}

impl<'a, L: Link + ?Sized> Session<'a, L> {
    pub fn new(l: &'a mut L) -> Self {
        Session { l, r: FrameReader::default(), timeout: Duration::from_secs(60) }
    }

    fn send(&mut self, req: &Request) -> Result<(), String> {
        self.l.write_all(req.line().as_bytes()).and_then(|_| self.l.flush()).map_err(|e| e.to_string())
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
            self.send(&Request::Hello)?;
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
        Err("the calculator's HP restore tool does not answer HELLO on the data port".into())
    }

    /// SHA-256 (hex) of blocks `first..first+count` read raw now (`unreadable` on a read error).
    pub fn hashes(&mut self, first: u32, count: u32) -> Result<Vec<String>, String> {
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(&Request::Hash(first, count))?;
        let mut out = Vec::new();
        loop {
            let f = self.next(self.timeout)?;
            match f.kind {
                Kind::Hash if f.block == first + out.len() as u32 => {
                    out.push(if statuses(&f.payload[32.min(f.payload.len())..]).iter().any(|s| *s != 0) {
                        "unreadable".to_string()
                    } else {
                        hash_of(&f)
                    })
                }
                Kind::End if out.len() == count as usize => return Ok(out),
                Kind::Error => return Err(format!("the calculator refused: {}", String::from_utf8_lossy(&f.payload))),
                k => return Err(format!("unexpected {k:?} frame for block {}", f.block)),
            }
        }
    }

    /// Declares the plan.
    pub fn begin(&mut self, first: u32, last: u32) -> Result<(), String> {
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(&Request::Begin(first, last))?;
        let f = self.next(Duration::from_secs(10))?;
        match f.kind {
            Kind::Info if kv(&parse_kv(&f.payload), "plan").is_some() => Ok(()),
            Kind::Error => Err(format!("the calculator refused the plan: {}", String::from_utf8_lossy(&f.payload))),
            k => Err(format!("unexpected {k:?} frame instead of the plan")),
        }
    }

    /// One block: `ERASE b` (`image` `None`) or `WRITE b sha256` and the image; its result.
    pub fn put(&mut self, block: u32, image: Option<&[u8]>) -> Result<Pairs, String> {
        self.r.drain(self.l, Duration::from_millis(50)).map_err(|e| e.to_string())?;
        match image {
            None => self.send(&Request::Erase(block))?,
            Some(img) => {
                self.send(&Request::Write(block, sha256(img)))?;
                let ready = self.next(Duration::from_secs(10))?;
                match ready.kind {
                    Kind::Info if kv(&parse_kv(&ready.payload), "ready") == Some("1") => {}
                    Kind::Error => {
                        return Err(format!("the calculator refused: {}", String::from_utf8_lossy(&ready.payload)))
                    }
                    k => return Err(format!("unexpected {k:?} frame instead of ready=1; nothing was sent")),
                }
                let frame = Frame { kind: Kind::Raw, flags: 0, block, payload: img.to_vec() };
                self.l.write_all(&frame.encode()).and_then(|_| self.l.flush()).map_err(|e| e.to_string())?;
            }
        }
        let end = self.next(Duration::from_secs(120))?;
        match end.kind {
            Kind::End => Ok(parse_kv(&end.payload)),
            Kind::Error => Err(format!("the calculator refused: {}", String::from_utf8_lossy(&end.payload))),
            k => Err(format!("unexpected {k:?} frame instead of the result")),
        }
    }
}

/// The calculator's tool, window and geometry are the HP restore kit's, for the backup's chip.
pub fn check_info(info: &Pairs, geo: &Geometry) -> Result<Vec<u32>, String> {
    let get = |k: &str| kv(info, k).unwrap_or("");
    if get("tool") != "pr1sme-hprestore" {
        return Err(format!(
            "the data port answers as {:?}, not pr1sme-hprestore (is it the HP restore kit?)",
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
        return Err("the calculator's NAND is not the backup's geometry".into());
    }
    if get("linux_bad_unknown") != "none" {
        return Err(format!("the calculator could not read its bad-block table for {}", get("linux_bad_unknown")));
    }
    match get("linux_bad_window") {
        "none" => Ok(vec![]),
        s => s.split(',').map(|x| x.parse().map_err(|_| format!("linux_bad_window={s:?}"))).collect(),
    }
}

/// The outcome of [`run`].
#[derive(Debug, Clone, Default)]
pub struct Run {
    /// Everything written verified on the calculator and again here.
    pub ok: bool,
    pub written: Vec<u32>,
    pub erased: Vec<u32>,
    /// The text for the owner.
    pub text: String,
    /// The log (every block's report).
    pub log: String,
}

/// The whole conversation after `HELLO` (whose info gave `bad_now`): hashes, decision, writes,
/// independent check. `confirmed`: the owner typed the confirmation (else nothing is written: a
/// dry run that prints the plan).
pub fn run<L: Link + ?Sized>(
    s: &mut Session<'_, L>,
    b: &Backup,
    mode: Mode,
    bad_now: &[u32],
    allow_unknown: bool,
    confirmed: bool,
) -> Result<Run, String> {
    let mut out = Run::default();
    let n = b.geo.blocks();
    let t = Instant::now();
    let now = s.hashes(WINDOW_FIRST, n - WINDOW_FIRST)?;
    out.text.push_str(&format!(
        "  read: blocks {WINDOW_FIRST}..{} hashed on the calculator in {:.0} s\n",
        n - 1,
        t.elapsed().as_secs_f64()
    ));
    let (plan, text) = decide(mode, b, &now, bad_now, allow_unknown)?;
    out.text.push_str(&text);
    out.log.push_str("\n== the plan, per block\n");
    out.log.push_str(&plan_listing(mode, b, &now, &plan));
    let todo: Vec<(u32, Action)> =
        plan.iter().copied().filter(|(_, a)| matches!(a, Action::Erase | Action::Write)).collect();
    if !confirmed {
        out.text.push_str("  (not confirmed: nothing written)\n");
        out.ok = true;
        return Ok(out);
    }
    if todo.is_empty() {
        out.text.push_str("  nothing to write: every good block already holds the backup's bytes\n");
        out.ok = true;
        return Ok(out);
    }
    let (first, last) = (todo[0].0, todo[todo.len() - 1].0);
    s.begin(first, last)?;
    let t = Instant::now();
    for (i, &(block, act)) in todo.iter().enumerate() {
        let img = match act {
            Action::Write => Some(b.block(block)?),
            _ => None,
        };
        let r = match s.put(block, img.as_deref()) {
            Ok(r) => r,
            Err(e) => {
                out.text.push_str(&format!("  FAIL  block {block}: {e}; the blocks after it were NOT touched\n"));
                return Ok(out);
            }
        };
        out.log.push_str(&format!("\n== block {block} ({:?})\n", act));
        for (k, v) in &r {
            out.log.push_str(&format!("{k}={v}\n"));
        }
        if kv(&r, "result") != Some("ok") {
            out.text.push_str(&format!(
                "  FAIL  block {block}: {} ({}); the blocks after it were NOT touched\n",
                kv(&r, "failed_step").unwrap_or("?"),
                kv(&r, "detail").unwrap_or("?")
            ));
            return Ok(out);
        }
        if act == Action::Write {
            out.written.push(block);
        } else {
            out.erased.push(block);
        }
        if (i + 1) % 256 == 0 {
            eprintln!("  {} of {} blocks done ({:.0} s)", i + 1, todo.len(), t.elapsed().as_secs_f64());
        }
    }
    out.text.push_str(&format!(
        "  ok    {} blocks written, {} erased, each read back on the calculator, in {:.0} s\n",
        out.written.len(),
        out.erased.len(),
        t.elapsed().as_secs_f64()
    ));
    // Independently: the window hashed again here (the proof: its range).
    let (a, z) = match mode {
        Mode::Restore => (WINDOW_FIRST, n - 1),
        Mode::Proof(a, z) => (a, z),
    };
    let again = s.hashes(a, z - a + 1)?;
    let mut wrong = Vec::new();
    for (i, h) in again.iter().enumerate() {
        let block = a + i as u32;
        let bad = plan.iter().any(|(k, x)| *k == block && *x == Action::Bad);
        if !bad && Some(h.as_str()) != b.hash(block) {
            wrong.push(block);
        }
    }
    if wrong.is_empty() {
        out.ok = true;
        out.text.push_str(&format!(
            "  ok    blocks {a}..{z} read again and compared here: every good block is the backup's, byte for byte\n"
        ));
    } else {
        out.text.push_str(&format!("  FAIL  blocks {wrong:?} differ from the backup when read again\n"));
    }
    Ok(out)
}

/// Writes a synthetic backup folder (tests): `blocks` blocks, `written` blocks holding a pattern
/// (seeded by `seed`), Linux's `bad` flags; returns its path's raw chip.
pub fn synth_backup(dir: &Path, geo: &Geometry, written: &[u32], bad: &[u32], seed: u8) -> io::Result<Vec<u8>> {
    std::fs::create_dir_all(dir)?;
    let mut chip = vec![0xFFu8; geo.raw_block() * geo.blocks() as usize];
    let mut tsv = String::from("block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\n");
    for k in 0..geo.blocks() {
        let blk = &mut chip[k as usize * geo.raw_block()..(k as usize + 1) * geo.raw_block()];
        if written.contains(&k) {
            for (i, x) in blk.iter_mut().enumerate() {
                if (i / geo.raw_page()) % 3 != 2 {
                    *x = (i as u8).wrapping_mul(seed).wrapping_add(k as u8) ^ (i >> 9) as u8;
                }
            }
        }
        let h = hex(&sha256(blk));
        tsv.push_str(&format!("{k}\t{}\t0\t0\t{h}\t{h}\n", u8::from(bad.contains(&k))));
    }
    std::fs::write(dir.join("blocks.tsv"), tsv)?;
    std::fs::write(dir.join("nand-raw.bin"), &chip)?;
    Ok(chip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> Geometry {
        Geometry { size: 64 * (128 << 10), erasesize: 128 << 10, writesize: 2048, oobsize: 64 }
    }

    fn backup(written: &[u32], bad: &[u32]) -> (tempdir::Dir, Backup) {
        let d = tempdir::Dir::new();
        synth_backup(d.path(), &geo(), written, bad, 7).unwrap();
        let b = Backup::open(d.path(), geo()).unwrap();
        (d, b)
    }

    mod tempdir {
        pub struct Dir(std::path::PathBuf);
        impl Dir {
            pub fn new() -> Dir {
                use std::sync::atomic::{AtomicU32, Ordering};
                static N: AtomicU32 = AtomicU32::new(0);
                let p = std::env::temp_dir().join(format!(
                    "hprestore-test-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn hashes_of(b: &Backup) -> Vec<String> {
        (WINDOW_FIRST..b.geo.blocks()).map(|k| b.hash(k).unwrap().to_string()).collect()
    }

    #[test]
    fn decides_per_block() {
        let (_d, b) = backup(&[4, 5, 6, 7, 10, 11, 30], &[20]);
        let mut now = hashes_of(&b);
        let ff = erased_hash(&b.geo);
        now[(10 - 4) as usize] = ff.clone(); // HP's data gone: write
        now[(40 - 4) as usize] = "ab".repeat(32); // something where the backup is erased: erase
        let (plan, text) = decide(Mode::Restore, &b, &now, &[50], false).unwrap();
        let act = |k: u32| plan.iter().find(|(b, _)| *b == k).unwrap().1;
        assert_eq!(act(10), Action::Write);
        assert_eq!(act(40), Action::Erase);
        assert_eq!(act(11), Action::Same);
        assert_eq!(act(20), Action::Bad);
        assert_eq!(act(50), Action::Bad, "bad on the calculator now");
        assert!(text.contains("went bad since the backup"));
        assert!(plan.iter().all(|(b, _)| *b >= 4));
        // Another calculator's backup (the DBBT blocks differ): refused.
        let mut other = now.clone();
        other[1] = ff.clone();
        assert!(decide(Mode::Restore, &b, &other, &[], false).unwrap_err().contains("this calculator's backup"));
        assert!(decide(Mode::Restore, &b, &other, &[], true).is_ok());
    }

    #[test]
    fn the_proof_rewrites_only_blocks_that_are_already_the_backups() {
        let (_d, b) = backup(&[4, 5, 6, 7, 12, 13], &[15]);
        let mut now = hashes_of(&b);
        let (plan, _) = decide(Mode::Proof(10, 20), &b, &now, &[], false).unwrap();
        let act = |k: u32| plan.iter().find(|(b, _)| *b == k).unwrap().1;
        assert_eq!((act(12), act(14), act(15)), (Action::Write, Action::Erase, Action::Bad));
        now[(18 - 4) as usize] = "cd".repeat(32);
        assert!(decide(Mode::Proof(10, 20), &b, &now, &[], false).unwrap_err().contains("HP has written there"));
        for r in [(3, 10), (10, 64), (20, 10)] {
            assert!(decide(Mode::Proof(r.0, r.1), &b, &hashes_of(&b), &[], false).is_err(), "{r:?}");
        }
    }
}
