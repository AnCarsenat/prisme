//! The computer's side: ask the calculator's reader for every block, twice, and write the
//! backup folder.
//!
//! 1. `HELLO`: the geometry, the bad blocks, the reader's read-only checks.
//! 2. Pass 1, `RAW`: every block, raw (data and spare areas as stored), written to
//!    `nand-raw.bin`; each frame's SHA-256 is checked, a damaged one is asked again.
//! 3. `ECC` of the boot area (the first blocks): the data areas through Linux's ECC, to
//!    `boot-ecc.bin`, with the correction counts per page (`boot-ecc.tsv`).
//! 4. Pass 2, `HASH`: every block read again; its SHA-256 must match pass 1's.
//! 5. A block whose two reads differ (or that had a read error) is read again, twice: the
//!    versions go to `flaky/`, the image keeps the version most reads agree on. Reported.
//! 6. `blocks.tsv` (per-block SHA-256 of both passes), `manifest.txt`, `summary.txt`,
//!    `SHA256SUMS`.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::link::{FrameReader, Link, RecvError};
use crate::nand::{Geometry, G2};
use crate::proto::{self, kv, parse_kv, statuses, EccPage, Frame, Kind, Request};
use crate::sha256::{hex, sha256, Sha256};

/// What to fetch, and where to.
#[derive(Debug, Clone)]
pub struct Options {
    /// The backup folder (created; must not exist, or be empty).
    pub out: PathBuf,
    /// First block of the range (0).
    pub first: u32,
    /// Blocks in the range (`None`: to the end of the chip).
    pub count: Option<u32>,
    /// Blocks of the boot area read through ECC (from block 0).
    pub ecc_blocks: u32,
    /// Extra reads of a block whose passes differ.
    pub extra_reads: u32,
    /// Name of this backup (the folder's), in the manifest.
    pub label: String,
    /// The kit's KIT-INFO, in the manifest.
    pub kit_info: String,
    /// Longest wait for the next frame.
    pub timeout: Duration,
    /// Refuse a NAND whose geometry is not the G2's.
    pub expect_g2: bool,
    /// Progress lines on stderr.
    pub progress: bool,
}

impl Options {
    /// Defaults for a full backup into `out`.
    pub fn new(out: PathBuf) -> Self {
        Options {
            out,
            first: 0,
            count: None,
            ecc_blocks: 32,
            extra_reads: 2,
            label: String::new(),
            kit_info: String::new(),
            timeout: Duration::from_secs(60),
            expect_g2: true,
            progress: false,
        }
    }
}

/// The result of a backup that ran to the end.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// Both passes agree everywhere, no read error, every whole-range hash matches.
    pub clean: bool,
    /// The summary (also `summary.txt`).
    pub summary: String,
    /// Blocks whose reads disagreed.
    pub flaky: Vec<u32>,
    /// Bad blocks (Linux's table).
    pub bad: Vec<u32>,
    /// SHA-256 of `nand-raw.bin`.
    pub image_sha256: String,
}

#[derive(Debug, Clone, Default)]
struct BlockState {
    flags1: u8,
    pass1: Option<[u8; 32]>,
    errors1: Vec<(u32, i32)>,
    pass2: Option<[u8; 32]>,
    flags2: u8,
    errors2: Vec<(u32, i32)>,
    note: String,
}

struct RangeResult {
    end: Vec<(String, String)>,
    uninterrupted: bool,
}

/// A failure that stopped the backup.
#[derive(Debug)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Failure(e.to_string())
    }
}

const MAX_RETRIES: u32 = 20;

struct Session<'a, L: Link + ?Sized> {
    l: &'a mut L,
    r: FrameReader,
    timeout: Duration,
    retries: u32,
    progress: bool,
}

impl<L: Link + ?Sized> Session<'_, L> {
    fn send(&mut self, req: Request) -> io::Result<()> {
        self.l.write_all(req.line().as_bytes())?;
        self.l.flush()
    }

    /// Stop whatever the reader is sending and forget it.
    fn resync(&mut self) -> io::Result<()> {
        self.send(Request::Stop)?;
        self.r.drain(self.l, Duration::from_millis(1500))
    }

    fn hello(&mut self) -> Result<Vec<(String, String)>, Failure> {
        for _ in 0..10 {
            self.resync()?;
            self.send(Request::Hello)?;
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                match self.r.next(self.l, Duration::from_secs(5)) {
                    Ok(f) if f.kind == Kind::Info => return Ok(parse_kv(&f.payload)),
                    Ok(_) => continue,
                    Err(RecvError::Io(e)) => return Err(e.into()),
                    Err(_) => break,
                }
            }
        }
        Err(Failure("the calculator's reader does not answer HELLO on the data port".into()))
    }

    /// Fetch `count` blocks from `first` with requests of `kind`, calling `each` per frame;
    /// damaged frames and silences are asked again.
    fn fetch(
        &mut self,
        kind: Kind,
        first: u32,
        count: u32,
        mut each: impl FnMut(&Frame) -> Result<(), Failure>,
    ) -> Result<RangeResult, Failure> {
        let req = |a: u32, n: u32| match kind {
            Kind::Raw => Request::Raw(a, n),
            Kind::Hash => Request::Hash(a, n),
            _ => Request::Ecc(a, n),
        };
        let end = first + count;
        let mut next = first;
        let mut uninterrupted = true;
        let t0 = Instant::now();
        let mut last_report = Instant::now();
        loop {
            self.send(req(next, end - next))?;
            loop {
                match self.r.next(self.l, self.timeout) {
                    Ok(f) if f.kind == kind && f.block == next => {
                        each(&f)?;
                        next += 1;
                        if self.progress && (last_report.elapsed() > Duration::from_secs(5) || next == end) {
                            last_report = Instant::now();
                            let done = next - first;
                            let rate = f64::from(done) / t0.elapsed().as_secs_f64().max(0.001);
                            let left = f64::from(end - next) / rate.max(0.001);
                            eprintln!(
                                "  {:?}: block {next} of {end} ({:.0}%), {:.1} blocks/s, about {:.0} min left",
                                kind,
                                100.0 * f64::from(done) / f64::from(count),
                                rate,
                                left / 60.0
                            );
                        }
                    }
                    Ok(f) if f.kind == Kind::End => {
                        if next == end {
                            return Ok(RangeResult { end: parse_kv(&f.payload), uninterrupted });
                        }
                        uninterrupted = false;
                        break; // ended early: ask for the rest
                    }
                    // The reader's answer to noise on the port (a modem prober's "AT"): ignored.
                    Ok(f) if f.kind == Kind::Error && f.payload.starts_with(b"unknown request") => continue,
                    Ok(f) if f.kind == Kind::Error => {
                        return Err(Failure(format!(
                            "the calculator refused: {}",
                            String::from_utf8_lossy(&f.payload)
                        )));
                    }
                    Ok(_) => continue, // a frame left over from an earlier request
                    Err(RecvError::Io(e)) => return Err(e.into()),
                    Err(e) => {
                        self.retries += 1;
                        uninterrupted = false;
                        eprintln!("  {:?} block {next}: {e}; asking again ({} so far)", kind, self.retries);
                        if self.retries > MAX_RETRIES {
                            return Err(Failure(format!("too many damaged frames or silences ({e})")));
                        }
                        self.resync()?;
                        break;
                    }
                }
            }
        }
    }
}

/// `(page in the block, errno)` of the pages that could not be read.
type PageErrors = Vec<(u32, i32)>;

fn errors_of(st: &[i32]) -> PageErrors {
    st.iter().enumerate().filter(|(_, s)| **s != 0).map(|(p, s)| (p as u32, *s)).collect()
}

fn file_sha256(path: &Path, from: u64, len: u64) -> io::Result<[u8; 32]> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(from))?;
    let mut h = Sha256::new();
    let mut left = len;
    let mut buf = vec![0u8; 1 << 20];
    while left > 0 {
        let n = (left as usize).min(buf.len());
        f.read_exact(&mut buf[..n])?;
        h.update(&buf[..n]);
        left -= n as u64;
    }
    Ok(h.finish())
}

fn bit_diff(a: &[u8], b: &[u8]) -> (u64, Vec<usize>) {
    let mut n = 0u64;
    let mut at = Vec::new();
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let d = (x ^ y).count_ones();
        if d > 0 {
            n += u64::from(d);
            if at.len() < 8 {
                at.push(i);
            }
        }
    }
    (n, at)
}

/// Write `SHA256SUMS` (sha256sum format) for every file under `dir` but itself.
pub fn seal(dir: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    fn walk(base: &Path, d: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        for e in fs::read_dir(d)? {
            let p = e?.path();
            if p.is_dir() {
                walk(base, &p, out)?;
            } else if p.file_name().is_some_and(|n| n != "SHA256SUMS") {
                out.push(p.strip_prefix(base).expect("under base").to_path_buf());
            }
        }
        Ok(())
    }
    walk(dir, dir, &mut files)?;
    files.sort();
    let mut s = String::new();
    for f in files {
        let len = fs::metadata(dir.join(&f))?.len();
        s.push_str(&format!("{}  {}\n", hex(&file_sha256(&dir.join(&f), 0, len)?), f.display()));
    }
    fs::write(dir.join("SHA256SUMS"), s)
}

/// Run a whole backup over `l`.
pub fn run<L: Link + ?Sized>(l: &mut L, o: &Options) -> Result<Outcome, Failure> {
    let start = Instant::now();
    if o.out.exists() && fs::read_dir(&o.out)?.next().is_some() {
        return Err(Failure(format!("{} exists and is not empty: refusing to overwrite a backup", o.out.display())));
    }
    fs::create_dir_all(&o.out)?;
    let mut s = Session { l, r: FrameReader::default(), timeout: o.timeout, retries: 0, progress: o.progress };

    // 1. HELLO.
    let info = s.hello()?;
    let num = |k: &str| kv(&info, k).and_then(|v| v.parse::<u64>().ok());
    let geo = match (num("size"), num("erasesize"), num("writesize"), num("oobsize")) {
        (Some(size), Some(e), Some(w), Some(oob)) => {
            Geometry { size, erasesize: e as u32, writesize: w as u32, oobsize: oob as u32 }
        }
        _ => return Err(Failure("the reader's description has no geometry".into())),
    };
    if !geo.is_sane() {
        return Err(Failure(format!("unusable geometry {geo:?}")));
    }
    if o.expect_g2 && geo != G2 {
        return Err(Failure(format!(
            "this NAND is not the G2's known one ({geo:?}, expected {G2:?}): nothing more was read; report it"
        )));
    }
    if kv(&info, "writeable") != Some("no") {
        return Err(Failure(
            "the reader did not confirm that the NAND device is read-only (writeable=no): stopping".into(),
        ));
    }
    if kv(&info, "protocol") != Some(&proto::VERSION.to_string()) {
        return Err(Failure(format!("protocol {:?}, this receiver speaks {}", kv(&info, "protocol"), proto::VERSION)));
    }
    let nblocks = geo.blocks();
    let first = o.first;
    let count = o.count.unwrap_or(nblocks.saturating_sub(first));
    if count == 0 || u64::from(first) + u64::from(count) > u64::from(nblocks) {
        return Err(Failure(format!("blocks {first}+{count}: the chip has {nblocks}")));
    }
    let rb = geo.raw_block() as u64;
    let ppb = geo.pages_per_block();
    let bad: Vec<u32> = kv(&info, "bad_blocks")
        .filter(|v| *v != "none")
        .map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_default();
    if o.progress {
        eprintln!(
            "  NAND: {} MiB, {} blocks of {} pages of {}+{} bytes; bad blocks (Linux's table): {}",
            geo.size >> 20,
            nblocks,
            ppb,
            geo.writesize,
            geo.oobsize,
            if bad.is_empty() { "none".to_string() } else { format!("{bad:?}") }
        );
    }

    // 2. Pass 1: raw.
    let image = o.out.join("nand-raw.bin");
    let img = OpenOptions::new().create_new(true).read(true).write(true).open(&image)?;
    img.set_len(u64::from(nblocks) * rb)?;
    let mut blocks: BTreeMap<u32, BlockState> = BTreeMap::new();
    let t1 = Instant::now();
    let p1 = s.fetch(Kind::Raw, first, count, |f| {
        let want = rb as usize + ppb as usize * 4;
        if f.payload.len() != want {
            return Err(Failure(format!("block {}: {} bytes, expected {want}", f.block, f.payload.len())));
        }
        let data = &f.payload[..rb as usize];
        img.write_all_at(data, u64::from(f.block) * rb)?;
        let st = statuses(&f.payload[rb as usize..]);
        let b = blocks.entry(f.block).or_default();
        b.flags1 = f.flags;
        b.pass1 = Some(sha256(data));
        b.errors1 = errors_of(&st);
        Ok(())
    })?;
    img.sync_all()?;
    let pass1_secs = t1.elapsed().as_secs_f64();
    let range_from = u64::from(first) * rb;
    let range_len = u64::from(count) * rb;
    let host1 = hex(&file_sha256(&image, range_from, range_len)?);
    let dev1 = kv(&p1.end, "sha256").unwrap_or("").to_string();
    let match1 = if p1.uninterrupted { Some(dev1 == host1) } else { None };

    // 3. The boot area through ECC.
    // (Within the range: a test range may start past it.)
    let ecc_first = first;
    let ecc_n = o.ecc_blocks.min(first + count).saturating_sub(ecc_first);
    let mut ecc_tsv = String::from("block\tpage\tstatus\tcorrected\tuncorrectable\tmax_bitflips\n");
    let (mut ecc_corr, mut ecc_unc, mut ecc_fail) = (0u32, 0u32, 0u32);
    if ecc_n > 0 {
        let ws = geo.writesize as usize;
        let mut eccf = File::create(o.out.join("boot-ecc.bin"))?;
        s.fetch(Kind::Ecc, ecc_first, ecc_n, |f| {
            let want = (ws + EccPage::SIZE) * ppb as usize;
            if f.payload.len() != want {
                return Err(Failure(format!("ECC block {}: {} bytes, expected {want}", f.block, f.payload.len())));
            }
            eccf.write_all(&f.payload[..ws * ppb as usize])?;
            for p in 0..ppb as usize {
                let off = ws * ppb as usize + p * EccPage::SIZE;
                let e = EccPage::get(&f.payload[off..off + EccPage::SIZE]);
                match e.status {
                    0 => {}
                    x if x == libc::EUCLEAN => ecc_corr += 1,
                    x if x == libc::EBADMSG => ecc_unc += 1,
                    _ => ecc_fail += 1,
                }
                ecc_tsv.push_str(&format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\n",
                    f.block, p, e.status, e.corrected, e.uncorrectable, e.max_bitflips
                ));
            }
            Ok(())
        })?;
        fs::write(o.out.join("boot-ecc.tsv"), &ecc_tsv)?;
    }

    // 4. Pass 2: every block read again, its hash only.
    let p2 = s.fetch(Kind::Hash, first, count, |f| {
        if f.payload.len() != 32 + ppb as usize * 4 {
            return Err(Failure(format!("hash of block {}: bad size", f.block)));
        }
        let b = blocks.entry(f.block).or_default();
        b.pass2 = Some(f.payload[..32].try_into().expect("32 bytes"));
        b.flags2 = f.flags;
        b.errors2 = errors_of(&statuses(&f.payload[32..]));
        Ok(())
    })?;
    let dev2 = kv(&p2.end, "sha256").unwrap_or("").to_string();
    let match2 = if p2.uninterrupted { Some(dev2 == host1) } else { None };

    // 5. Blocks whose reads disagree, or that had read errors: read again.
    let suspects: Vec<u32> = blocks
        .iter()
        .filter(|(_, b)| b.pass1 != b.pass2 || !b.errors1.is_empty() || !b.errors2.is_empty())
        .map(|(k, _)| *k)
        .collect();
    let mut flaky = Vec::new();
    let mut replaced = Vec::new();
    if !suspects.is_empty() {
        fs::create_dir_all(o.out.join("flaky"))?;
    }
    for &blk in &suspects {
        let mut p1data = vec![0u8; rb as usize];
        img.read_exact_at(&mut p1data, u64::from(blk) * rb)?;
        fs::write(o.out.join(format!("flaky/block-{blk:04}-read-1.bin")), &p1data)?;
        let st = blocks[&blk].clone();
        // (hash, data if kept, read without error)
        let mut reads: Vec<([u8; 32], Option<Vec<u8>>, bool)> = vec![
            (st.pass1.expect("pass 1"), Some(p1data.clone()), st.errors1.is_empty()),
            (st.pass2.expect("pass 2"), None, st.errors2.is_empty()),
        ];
        let mut notes = Vec::new();
        for k in 0..o.extra_reads {
            let mut got: Option<(Vec<u8>, PageErrors)> = None;
            s.fetch(Kind::Raw, blk, 1, |f| {
                got = Some((f.payload[..rb as usize].to_vec(), errors_of(&statuses(&f.payload[rb as usize..]))));
                Ok(())
            })?;
            let (data, errs) = got.expect("one frame");
            fs::write(o.out.join(format!("flaky/block-{blk:04}-read-{}.bin", k + 3)), &data)?;
            let (bits, at) = bit_diff(&p1data, &data);
            notes.push(format!("read {}: {bits} bit(s) differ from pass 1 (first at bytes {at:?})", k + 3));
            reads.push((sha256(&data), Some(data), errs.is_empty()));
        }
        // The version most error-free reads agree on; pass 1 when tied.
        let mut best: Option<([u8; 32], usize)> = None;
        for (h, _, ok) in &reads {
            if !ok {
                continue;
            }
            let n = reads.iter().filter(|(x, _, ok2)| x == h && *ok2).count();
            if best.is_none_or_lt(n) {
                best = Some((*h, n));
            }
        }
        let distinct = {
            let mut v: Vec<[u8; 32]> = reads.iter().map(|r| r.0).collect();
            v.sort();
            v.dedup();
            v.len()
        };
        if distinct > 1 {
            flaky.push(blk);
        }
        let decision = match best {
            Some((h, n)) if h != reads[0].0 && n >= 2 => {
                if let Some(data) = reads.iter().find_map(|(x, d, _)| if *x == h { d.clone() } else { None }) {
                    img.write_all_at(&data, u64::from(blk) * rb)?;
                    replaced.push(blk);
                    format!("image holds the version {n} reads agree on (not pass 1's)")
                } else {
                    format!("{n} reads agree on a version only pass 2 hashed: image keeps pass 1")
                }
            }
            Some((_, n)) => format!("image keeps pass 1's version ({n} error-free reads agree)"),
            None => "no read without error: image keeps pass 1".to_string(),
        };
        notes.push(decision);
        blocks.get_mut(&blk).expect("block").note = format!("{distinct} distinct version(s); {}", notes.join("; "));
    }
    img.sync_all()?;
    drop(img);
    let image_sha = hex(&file_sha256(&image, 0, u64::from(nblocks) * rb)?);
    let range_sha = hex(&file_sha256(&image, range_from, range_len)?);

    // 6. The records.
    let mut tsv = String::from("block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote\n");
    let mut err_pages = 0usize;
    for (k, b) in &blocks {
        err_pages += b.errors1.len();
        let e = |v: &[(u32, i32)]| {
            if v.is_empty() {
                "0".to_string()
            } else {
                v.iter().map(|(p, s)| format!("p{p}:{s}")).collect::<Vec<_>>().join(",")
            }
        };
        tsv.push_str(&format!(
            "{k}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            u8::from(b.flags1 & proto::FLAG_BAD != 0),
            e(&b.errors1),
            e(&b.errors2),
            b.pass1.map(|h| hex(&h)).unwrap_or_default(),
            b.pass2.map(|h| hex(&h)).unwrap_or_default(),
            b.note
        ));
    }
    fs::write(o.out.join("blocks.tsv"), tsv)?;

    let yn = |m: Option<bool>| match m {
        Some(true) => "yes",
        Some(false) => "NO",
        None => "not available (a range was asked again)",
    };
    let whole = first == 0 && count == nblocks;
    let clean = suspects.is_empty() && match1 != Some(false) && match2 != Some(false);
    let mb = range_len as f64 / 1e6;
    let list = |v: &[u32]| if v.is_empty() { "none".to_string() } else { format!("{v:?}") };
    let summary = format!(
        "Pr1sme G2 NAND backup {label}: {verdict}\n\
         \x20 image           nand-raw.bin, {bytes} bytes ({blocks} blocks x {ppb} pages x {page} bytes, data then spare, as stored)\n\
         \x20 image SHA-256   {image_sha}\n\
         \x20 range           blocks {first}..{last}{partial}\n\
         \x20 pass 1 (raw)    {mb:.0} MB in {p1:.0} s ({rate:.2} MB/s); calculator's SHA-256 of the range matches: {m1}\n\
         \x20 pass 2 (again)  calculator's SHA-256 of its second read matches pass 1: {m2}\n\
         \x20 blocks that read differently: {flaky}{replaced}\n\
         \x20 pages with read errors: {err_pages}\n\
         \x20 bad blocks (Linux's table, from the factory markers): {bad}\n\
         \x20 boot area through ECC: {ecc_n} blocks; pages corrected {ecc_corr}, not correctable {ecc_unc}, not read {ecc_fail} \
         (Linux's ECC layout may differ from HP's: phase 2 decodes the raw image)\n\
         \x20 damaged frames asked again: {retries}; stray bytes skipped: {skipped}\n",
        label = o.label,
        verdict = if clean { "complete, both reads agree" } else { "complete, WITH WARNINGS (see below)" },
        bytes = u64::from(nblocks) * rb,
        blocks = nblocks,
        page = geo.raw_page(),
        first = first,
        last = first + count - 1,
        partial = if whole { " (the whole chip)" } else { " (NOT the whole chip: a test range)" },
        p1 = pass1_secs,
        rate = mb / pass1_secs.max(0.001),
        m1 = yn(match1),
        m2 = yn(match2),
        flaky = list(&flaky),
        replaced = if replaced.is_empty() { String::new() } else { format!(" (image holds the majority version of {replaced:?})") },
        bad = list(&bad),
        retries = s.retries,
        skipped = s.r.skipped,
    );
    fs::write(o.out.join("summary.txt"), &summary)?;

    let mut m = String::new();
    m.push_str(
        "# Pr1sme HP Prime G2 NAND backup (phase 1, read-only). Send summary.txt and this file, not the image.\n",
    );
    m.push_str(&format!("label={}\nreceiver=prisme-g2-backup {}\n", o.label, env!("CARGO_PKG_VERSION")));
    m.push_str(&format!("duration_s={:.0}\n", start.elapsed().as_secs_f64()));
    m.push_str("\n[kit]\n");
    for line in o.kit_info.lines() {
        m.push_str(&format!("kit: {line}\n"));
    }
    m.push_str("\n[calculator]\n");
    for (k, v) in &info {
        m.push_str(&format!("{k}={v}\n"));
    }
    m.push_str("\n[result]\n");
    m.push_str(&format!(
        "clean={}\nimage=nand-raw.bin\nimage_bytes={}\nimage_sha256={}\nimage_layout=block-major, page-major, {} data bytes then {} spare bytes per page, physical order (no ECC, no block-mark swap)\n\
         range_first={}\nrange_count={}\nrange_sha256={}\npass1_calculator_sha256={}\npass1_match={}\npass2_calculator_sha256={}\npass2_match={}\n\
         pass1_seconds={:.1}\nbad_blocks={}\nflaky_blocks={}\nreplaced_blocks={}\nread_error_pages={}\n\
         ecc_blocks={}\necc_pages_corrected={}\necc_pages_uncorrectable={}\necc_pages_failed={}\ntransport_retries={}\nbytes_skipped={}\n",
        clean,
        u64::from(nblocks) * rb,
        image_sha,
        geo.writesize,
        geo.oobsize,
        first,
        count,
        range_sha,
        dev1,
        yn(match1),
        dev2,
        yn(match2),
        pass1_secs,
        list(&bad),
        list(&flaky),
        list(&replaced),
        err_pages,
        ecc_n,
        ecc_corr,
        ecc_unc,
        ecc_fail,
        s.retries,
        s.r.skipped
    ));
    for (k, b) in &blocks {
        if !b.note.is_empty() {
            m.push_str(&format!("block_{k}={}\n", b.note));
        }
    }
    fs::write(o.out.join("manifest.txt"), m)?;
    seal(&o.out)?;
    Ok(Outcome { clean, summary, flaky, bad, image_sha256: image_sha })
}

trait BestExt {
    fn is_none_or_lt(&self, n: usize) -> bool;
}
impl BestExt for Option<([u8; 32], usize)> {
    fn is_none_or_lt(&self, n: usize) -> bool {
        match self {
            None => true,
            Some((_, m)) => n > *m,
        }
    }
}
