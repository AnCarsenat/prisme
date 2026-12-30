//! The computer's side of the Pr1sme install: what the calculator's blocks 12..4095 hold now,
//! compared block by block with what they must hold after the install (Pr1sme's image from block
//! 77, [`crate::image`]; every other block erased: HP's firmware images 12..76 and HP OS's storage
//! are gone, so nothing can start HP until `restore-hp.sh`), and the plan.
//!
//! 1. `HELLO`: the tool, its window (12..4095 of a chip the backup's size), Linux's bad blocks.
//! 2. `HASH 12 n`: every block of the window hashed raw on the calculator.
//! 3. [`decide`]: per block **bad** (Linux's flag on the calculator or in the backup: never
//!    written, skipped by the image), **same** (it already holds its target), **erase** (its
//!    target is erased: `ERASE`, nothing sent), **write** (`WRITE` its raw image). The plan is
//!    printed per block, with both hashes, into the log.
//! 4. (`install-pr1sme.sh`: the owner reads the plan and types `INSTALL PR1SME`.)
//! 5. `BEGIN first last`, then the blocks ascending; the first failure stops.
//! 6. Independently: every block hashed again, compared here with its target.
//!
//! The uninstall is `tools/g2/restore/restore-hp.sh` (the backup's blocks 4..4095, proven on the
//! owner's G2).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use prisme_g2_backup::link::{FrameReader, Link, RecvError};
use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::proto::{kv, parse_kv, statuses, Frame, Kind};
use prisme_g2_backup::sha256::{hex, sha256};

use crate::proto::Request;
use crate::serve::hash_of;
use crate::window::{WINDOW_FIRST, WINDOW_LAST};

/// What the owner types before the install.
pub const CONFIRM_INSTALL: &str = "INSTALL PR1SME";

/// `key=value` pairs.
pub type Pairs = Vec<(String, String)>;

/// SHA-256 (hex) of an erased raw block of `geo`.
pub fn erased_hash(geo: &Geometry) -> String {
    hex(&sha256(&vec![0xFF; geo.raw_block()]))
}

/// What to do with one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Bad: never written (the image skips it).
    Bad,
    /// Already its target.
    Same,
    /// Its target is erased: erase it.
    Erase,
    /// Write its raw image.
    Write,
}

/// The plan: per block of `12..geo.blocks()`, its action. `now`: the calculator's hashes from block
/// 12 (`"unreadable"` when a page could not be read); `targets`: the image's blocks (raw); `bad`:
/// the blocks the image skips (it must hold every Linux-bad block of the calculator, `bad_now`).
/// Returns the plan and its per-block listing (action, the calculator's hash, the target's).
pub fn decide(
    geo: &Geometry,
    now: &[String],
    targets: &BTreeMap<u32, Vec<u8>>,
    bad: &[u32],
    bad_now: &[u32],
) -> Result<(Vec<(u32, Action)>, String), String> {
    let n = geo.blocks();
    if now.len() != (n - WINDOW_FIRST) as usize {
        return Err(format!("{} hashes from the calculator, {} blocks expected", now.len(), n - WINDOW_FIRST));
    }
    if let Some(b) = bad_now.iter().find(|b| !bad.contains(b)) {
        return Err(format!("block {b} is bad on the calculator but not skipped by the image: nothing written"));
    }
    if let Some(b) = targets.keys().find(|b| bad.contains(b) || **b < WINDOW_FIRST || **b >= n) {
        return Err(format!("the image has block {b}, which is bad or outside the region: nothing written"));
    }
    let ff = erased_hash(geo);
    let mut plan = Vec::new();
    let mut list = String::from("block\taction\tnow_sha256\ttarget_sha256\n");
    for block in WINDOW_FIRST..n {
        let now_h = &now[(block - WINDOW_FIRST) as usize];
        let (act, want) = if bad.contains(&block) {
            (Action::Bad, "never-written".to_string())
        } else {
            let want = targets.get(&block).map_or_else(|| ff.clone(), |t| hex(&sha256(t)));
            let act = if *now_h == want {
                Action::Same
            } else if want == ff {
                Action::Erase
            } else {
                Action::Write
            };
            (act, want)
        };
        let name = match act {
            Action::Bad => "bad",
            Action::Same => "same",
            Action::Erase if block < prisme_g2_loader::osimage::REGION_FIRST => "erase-hp-firmware",
            Action::Erase => "erase",
            Action::Write => "write",
        };
        list.push_str(&format!("{block}\t{name}\t{now_h}\t{want}\n"));
        plan.push((block, act));
    }
    Ok((plan, list))
}

/// The plan in a few lines.
pub fn summary(plan: &[(u32, Action)], erased_now: usize) -> String {
    let count = |a: Action| plan.iter().filter(|(_, x)| *x == a).count();
    let bad: Vec<u32> = plan.iter().filter(|(_, a)| *a == Action::Bad).map(|(b, _)| *b).collect();
    format!(
        "  blocks {WINDOW_FIRST}..{}: {} to write (Pr1sme's image), {} to erase (HP's firmware images 12..76 and HP OS's \
         storage: GONE after this), {} already as wanted ({erased_now} erased now), {} bad (never written: {bad:?})\n",
        plan.last().map_or(WINDOW_FIRST, |p| p.0),
        count(Action::Write),
        count(Action::Erase),
        count(Action::Same),
        count(Action::Bad),
    )
}

/// A conversation with `pr1sme-osinstall`.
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
        Err("the calculator's Pr1sme install tool does not answer HELLO on the data port".into())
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

/// The calculator's tool, window and geometry are the Pr1sme install kit's, for the backup's chip.
/// Returns Linux's bad blocks of the region.
pub fn check_info(info: &Pairs, geo: &Geometry) -> Result<Vec<u32>, String> {
    let get = |k: &str| kv(info, k).unwrap_or("");
    if get("tool") != "pr1sme-osinstall" {
        return Err(format!(
            "the data port answers as {:?}, not pr1sme-osinstall (is it the Pr1sme install kit?)",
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
    pub ok: bool,
    pub written: Vec<u32>,
    pub erased: Vec<u32>,
    pub text: String,
    pub log: String,
}

/// The conversation after `HELLO`: hashes, the plan (printed, per block into the log), then, if
/// `confirmed`, the writes and the independent check.
pub fn run<L: Link + ?Sized>(
    s: &mut Session<'_, L>,
    geo: &Geometry,
    targets: &BTreeMap<u32, Vec<u8>>,
    bad: &[u32],
    bad_now: &[u32],
    confirmed: bool,
) -> Result<Run, String> {
    let mut out = Run::default();
    let n = geo.blocks();
    let t = Instant::now();
    let now = s.hashes(WINDOW_FIRST, n - WINDOW_FIRST)?;
    out.text.push_str(&format!(
        "  read: blocks {WINDOW_FIRST}..{} hashed on the calculator in {:.0} s\n",
        n - 1,
        t.elapsed().as_secs_f64()
    ));
    let (plan, list) = decide(geo, &now, targets, bad, bad_now)?;
    let ff = erased_hash(geo);
    out.text.push_str(&summary(&plan, now.iter().filter(|h| **h == ff).count()));
    out.log.push_str("\n== the plan, per block\n");
    out.log.push_str(&list);
    if !confirmed {
        out.text.push_str("  (not confirmed: nothing written)\n");
        out.ok = true;
        return Ok(out);
    }
    let todo: Vec<(u32, Action)> =
        plan.iter().copied().filter(|(_, a)| matches!(a, Action::Erase | Action::Write)).collect();
    if !todo.is_empty() {
        s.begin(todo[0].0, todo[todo.len() - 1].0)?;
    }
    let t = Instant::now();
    for (i, &(block, act)) in todo.iter().enumerate() {
        let img = if act == Action::Write { targets.get(&block).map(Vec::as_slice) } else { None };
        let r = match s.put(block, img) {
            Ok(r) => r,
            Err(e) => {
                out.text.push_str(&format!("  FAIL  block {block}: {e}; the blocks after it were NOT touched\n"));
                return Ok(out);
            }
        };
        out.log.push_str(&format!("\n== block {block} ({act:?})\n"));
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
    let again = s.hashes(WINDOW_FIRST, n - WINDOW_FIRST)?;
    let (plan2, _) = decide(geo, &again, targets, bad, bad_now)?;
    let wrong: Vec<u32> =
        plan2.iter().filter(|(_, a)| matches!(a, Action::Erase | Action::Write)).map(|(b, _)| *b).collect();
    if wrong.is_empty() {
        out.ok = true;
        out.text.push_str(&format!(
            "  ok    blocks {WINDOW_FIRST}..{} read again and compared here: every good block holds its target\n",
            n - 1
        ));
    } else {
        out.text.push_str(&format!("  FAIL  blocks {wrong:?} differ from their targets when read again\n"));
    }
    Ok(out)
}
