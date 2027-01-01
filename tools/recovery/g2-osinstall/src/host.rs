//! The computer's side of the Pr1sme install: what the calculator's blocks 12..4095 hold now,
//! compared block by block with what they must hold after the install (Pr1sme's image from block
//! 77, [`crate::image`]; every other block of 12..511 erased: HP's firmware images 12..76 and HP
//! OS's storage are gone, so nothing can start HP until `restore-hp.sh`; blocks 512..4095, Pr1sme's
//! storage, kept or erased: [`Storage`]), and the plan.
//!
//! 1. `HELLO`: the tool, its window (12..4095 of a chip the backup's size), Linux's bad blocks.
//! 2. `HASH 12 n`: every block of the window hashed raw on the calculator.
//! 3. [`storage`]: blocks 512..4095 kept (`keep`: Pr1sme's files from an earlier install) or erased
//!    (`wipe`); `auto` (the default) reads a few of their non-erased blocks raw (`RAW`): all of them
//!    UBI blocks, kept; none, erased (HP OS's storage after `restore-hp.sh`); some, refused.
//! 4. [`decide`]: per block **bad** (Linux's flag on the calculator or in the backup: never
//!    written, skipped by the image), **keep** (Pr1sme's storage, kept), **same** (it already holds
//!    its target), **erase** (its target is erased: `ERASE`, nothing sent), **write** (`WRITE` its
//!    raw image). The plan is printed per block, with both hashes, into the log.
//! 5. (`install-pr1sme.sh`: the owner reads the plan and types `INSTALL PR1SME`.)
//! 6. `BEGIN first last`, then the blocks ascending; the first failure stops.
//! 7. Independently: every block hashed again, compared here with its target.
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
use crate::window::{in_storage, STORAGE_FIRST, WINDOW_FIRST, WINDOW_LAST};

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
    /// Pr1sme's storage, kept: never written.
    Keep,
    /// Already its target.
    Same,
    /// Its target is erased: erase it.
    Erase,
    /// Write its raw image.
    Write,
}

/// What happens to Pr1sme's storage (blocks [`STORAGE_FIRST`]..4095, the G2 kit's UBI partition).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// Never written: the files of an earlier install stay.
    Keep,
    /// Erased like the rest of the region: the next NAND boot starts with no files.
    Wipe,
}

/// The owner's choice (`--storage`): `Auto` decides from the blocks themselves ([`storage`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageChoice {
    Auto,
    Keep,
    Wipe,
}

impl StorageChoice {
    /// `auto`, `keep` or `wipe`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(StorageChoice::Auto),
            "keep" => Some(StorageChoice::Keep),
            "wipe" => Some(StorageChoice::Wipe),
            _ => None,
        }
    }
}

/// How many non-erased storage blocks `auto` reads raw.
pub const STORAGE_SAMPLES: usize = 8;

/// The raw block's first page holds a UBI erase-counter header: its magic `UBI#` among the first
/// 64 bytes (the data of the page starts after the GPMI's metadata bytes in the raw layout; at 0 on
/// a chip without them).
pub fn looks_like_ubi(raw_block: &[u8]) -> bool {
    raw_block.get(..64).is_some_and(|p| p.windows(4).any(|w| w == b"UBI#"))
}

/// The storage blocks `auto` reads: up to [`STORAGE_SAMPLES`] of the non-erased, good, readable
/// ones, spread from the first to the last.
pub fn storage_samples(geo: &Geometry, now: &[String], bad: &[u32]) -> Vec<u32> {
    let ff = erased_hash(geo);
    let used: Vec<u32> = (STORAGE_FIRST..geo.blocks())
        .filter(|b| !bad.contains(b))
        .filter(|b| now.get((b - WINDOW_FIRST) as usize).is_some_and(|h| *h != ff && h != "unreadable"))
        .collect();
    if used.len() <= STORAGE_SAMPLES {
        return used;
    }
    let mut out: Vec<u32> = (0..STORAGE_SAMPLES).map(|i| used[i * (used.len() - 1) / (STORAGE_SAMPLES - 1)]).collect();
    out.dedup();
    out
}

/// `auto`'s decision from the sampled blocks (raw): none sampled (all erased) or all UBI: keep;
/// none UBI: wipe (not Pr1sme's: HP OS's storage after `restore-hp.sh`); some: refused (nothing is
/// written; the owner chooses `--storage keep` or `--storage wipe`).
pub fn storage_from_samples(samples: &[(u32, bool)]) -> Result<(Storage, String), String> {
    let ubi: Vec<u32> = samples.iter().filter(|(_, u)| *u).map(|(b, _)| *b).collect();
    let other: Vec<u32> = samples.iter().filter(|(_, u)| !*u).map(|(b, _)| *b).collect();
    match (ubi.is_empty(), other.is_empty()) {
        (true, true) => Ok((Storage::Keep, "erased: nothing to keep or to erase".into())),
        (false, true) => Ok((Storage::Keep, format!("Pr1sme's storage (UBI in blocks {ubi:?}): KEPT"))),
        (true, false) => Ok((
            Storage::Wipe,
            format!("not Pr1sme's storage (no UBI header in blocks {other:?}: HP OS's data?): ERASED"),
        )),
        (false, false) => Err(format!(
            "blocks {STORAGE_FIRST}.. hold UBI blocks ({ubi:?}) and others ({other:?}): choose --storage keep (Pr1sme's \
             files, the others repaired by UBI or refused at boot) or --storage wipe (no files); nothing written"
        )),
    }
}

/// The plan: per block of `12..geo.blocks()`, its action. `now`: the calculator's hashes from block
/// 12 (`"unreadable"` when a page could not be read); `targets`: the image's blocks (raw), all below
/// [`STORAGE_FIRST`]; `bad`: the blocks the image skips (it must hold every Linux-bad block of the
/// calculator, `bad_now`); `storage`: what happens to blocks [`STORAGE_FIRST`].. (kept: never
/// written). Returns the plan and its per-block listing (action, the calculator's hash, the
/// target's).
pub fn decide(
    geo: &Geometry,
    now: &[String],
    targets: &BTreeMap<u32, Vec<u8>>,
    bad: &[u32],
    bad_now: &[u32],
    storage: Storage,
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
    if let Some(b) = targets.keys().find(|b| **b >= STORAGE_FIRST) {
        return Err(format!(
            "the image reaches block {b}, Pr1sme's storage (blocks {STORAGE_FIRST}..): too big, nothing written"
        ));
    }
    let ff = erased_hash(geo);
    let mut plan = Vec::new();
    let mut list = String::from("block\taction\tnow_sha256\ttarget_sha256\n");
    for block in WINDOW_FIRST..n {
        let now_h = &now[(block - WINDOW_FIRST) as usize];
        let (act, want) = if bad.contains(&block) {
            (Action::Bad, "never-written".to_string())
        } else if storage == Storage::Keep && in_storage(block) {
            (Action::Keep, "kept".to_string())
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
            Action::Keep => "keep-storage",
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
         storage: GONE after this), {} already as wanted ({erased_now} erased now), {} kept (Pr1sme's storage, \
         blocks {STORAGE_FIRST}..), {} bad (never written: {bad:?})\n",
        plan.last().map_or(WINDOW_FIRST, |p| p.0),
        count(Action::Write),
        count(Action::Erase),
        count(Action::Same),
        count(Action::Keep),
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

    /// Block `block` read raw now (every page as stored; `Err` on a read error).
    pub fn raw_block(&mut self, block: u32) -> Result<Vec<u8>, String> {
        self.r.drain(self.l, Duration::from_millis(200)).map_err(|e| e.to_string())?;
        self.send(&Request::Raw(block, 1))?;
        let f = self.next(self.timeout)?;
        let data = match f.kind {
            Kind::Raw if f.block == block => f.payload,
            Kind::Error => return Err(format!("the calculator refused: {}", String::from_utf8_lossy(&f.payload))),
            k => return Err(format!("unexpected {k:?} frame for block {}", f.block)),
        };
        let end = self.next(self.timeout)?;
        if end.kind != Kind::End {
            return Err(format!("unexpected {:?} frame after block {block}", end.kind));
        }
        if f.flags & prisme_g2_backup::proto::FLAG_READ_ERROR != 0 {
            return Err(format!("block {block} could not be read"));
        }
        Ok(data)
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

/// What happens to Pr1sme's storage: the owner's `choice`, or for `Auto` the raw samples of its
/// non-erased blocks ([`storage_samples`], [`storage_from_samples`]); and a line for the plan.
pub fn storage<L: Link + ?Sized>(
    s: &mut Session<'_, L>,
    geo: &Geometry,
    now: &[String],
    bad: &[u32],
    choice: StorageChoice,
) -> Result<(Storage, String), String> {
    if geo.blocks() <= STORAGE_FIRST {
        return Ok((Storage::Keep, "none on this chip".into()));
    }
    match choice {
        StorageChoice::Keep => Ok((Storage::Keep, "KEPT (--storage keep)".into())),
        StorageChoice::Wipe => {
            Ok((Storage::Wipe, "ERASED (--storage wipe): Pr1sme's files are gone after this".into()))
        }
        StorageChoice::Auto => {
            let mut samples = Vec::new();
            for b in storage_samples(geo, now, bad) {
                let raw = s.raw_block(b)?;
                samples.push((b, looks_like_ubi(&raw)));
            }
            storage_from_samples(&samples)
        }
    }
}

/// The conversation after `HELLO`: hashes, the storage's fate, the plan (printed, per block into
/// the log), then, if `confirmed`, the writes and the independent check.
pub fn run<L: Link + ?Sized>(
    s: &mut Session<'_, L>,
    geo: &Geometry,
    targets: &BTreeMap<u32, Vec<u8>>,
    bad: &[u32],
    bad_now: &[u32],
    choice: StorageChoice,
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
    let (keep, why) = storage(s, geo, &now, bad, choice)?;
    out.text.push_str(&format!("  Pr1sme's storage (blocks {STORAGE_FIRST}..{}): {why}\n", n - 1));
    let (plan, list) = decide(geo, &now, targets, bad, bad_now, keep)?;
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
    let (plan2, _) = decide(geo, &again, targets, bad, bad_now, keep)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_g2_backup::nand::G2;

    fn geo(blocks: u32) -> Geometry {
        Geometry { size: u64::from(blocks) * u64::from(G2.erasesize), ..G2 }
    }

    #[test]
    fn the_storage_is_kept_or_erased_and_never_reached_by_the_image() {
        let g = geo(600);
        let ff = erased_hash(&g);
        let mut now: Vec<String> = (WINDOW_FIRST..600).map(|_| ff.clone()).collect();
        let used = |b: u32| (b - WINDOW_FIRST) as usize;
        now[used(100)] = "aa".into();
        now[used(520)] = "bb".into();
        let targets = BTreeMap::from([(77u32, vec![0u8; g.raw_block()])]);
        let (plan, list) = decide(&g, &now, &targets, &[530], &[530], Storage::Keep).unwrap();
        let act = |b: u32| plan.iter().find(|(k, _)| *k == b).unwrap().1;
        assert_eq!(act(77), Action::Write);
        assert_eq!(act(100), Action::Erase, "HP's storage below 512 is erased");
        assert_eq!(act(511), Action::Same);
        assert_eq!(act(512), Action::Keep);
        assert_eq!(act(520), Action::Keep, "Pr1sme's files kept");
        assert_eq!(act(530), Action::Bad);
        assert!(list.contains("\n520\tkeep-storage\tbb\tkept\n"));
        let (plan, _) = decide(&g, &now, &targets, &[530], &[530], Storage::Wipe).unwrap();
        assert_eq!(plan.iter().find(|(k, _)| *k == 520).unwrap().1, Action::Erase, "--storage wipe");
        assert_eq!(plan.iter().find(|(k, _)| *k == 530).unwrap().1, Action::Bad, "never a bad block");
        // An image reaching block 512 is refused.
        let big = BTreeMap::from([(512u32, vec![0u8; g.raw_block()])]);
        assert!(decide(&g, &now, &big, &[], &[], Storage::Keep).unwrap_err().contains("Pr1sme's storage"));
        assert!(decide(&g, &now, &big, &[], &[], Storage::Wipe).is_err());
    }

    #[test]
    fn auto_keeps_ubi_erases_anything_else_and_refuses_a_mix() {
        let g = geo(4096);
        let ff = erased_hash(&g);
        let mut now: Vec<String> = (WINDOW_FIRST..4096).map(|_| ff.clone()).collect();
        assert!(storage_samples(&g, &now, &[]).is_empty(), "all erased: nothing to read");
        assert_eq!(storage_from_samples(&[]).unwrap().0, Storage::Keep);
        for b in [600u32, 601, 2018, 4000] {
            now[(b - WINDOW_FIRST) as usize] = format!("{b}");
        }
        now[(700 - WINDOW_FIRST) as usize] = "unreadable".into();
        now[(300 - WINDOW_FIRST) as usize] = "below".into();
        assert_eq!(storage_samples(&g, &now, &[2018]), vec![600, 601, 4000], "good, readable, from 512");
        for b in 1000..1100 {
            now[(b - WINDOW_FIRST) as usize] = format!("{b}");
        }
        let s = storage_samples(&g, &now, &[]);
        assert_eq!(s.len(), STORAGE_SAMPLES);
        assert_eq!((s[0], *s.last().unwrap()), (600, 4000), "spread from the first to the last");
        assert_eq!(storage_from_samples(&[(600, true), (900, true)]).unwrap().0, Storage::Keep);
        assert_eq!(storage_from_samples(&[(600, false), (900, false)]).unwrap().0, Storage::Wipe);
        assert!(storage_from_samples(&[(600, true), (900, false)]).unwrap_err().contains("nothing written"));
        let mut raw = vec![0xFFu8; g.raw_block()];
        assert!(!looks_like_ubi(&raw));
        raw[10..14].copy_from_slice(b"UBI#");
        assert!(looks_like_ubi(&raw), "after the GPMI's metadata bytes");
        raw[10..14].copy_from_slice(b"\0\0\0\0");
        raw[100..104].copy_from_slice(b"UBI#");
        assert!(!looks_like_ubi(&raw), "only at the start of the page");
        assert_eq!(StorageChoice::parse("auto"), Some(StorageChoice::Auto));
        assert_eq!(StorageChoice::parse("wipe"), Some(StorageChoice::Wipe));
        assert_eq!(StorageChoice::parse("keep"), Some(StorageChoice::Keep));
        assert_eq!(StorageChoice::parse("erase"), None);
    }
}
