//! `--diff A B`: which blocks changed between two backups of the same calculator (phase 4
//! evidence: does HP OS ever write in the blocks that read erased?). Read-only.
//!
//! A and B are backup folders (their `blocks.tsv`: per-block SHA-256 of both passes, Linux's bad
//! flag) or raw images (`nand-raw.bin`, hashed here block by block). A block is **erased** when
//! every byte, spare areas included, is 0xFF (the same rule as the layout's map), recognised in
//! `blocks.tsv` by the SHA-256 of an erased block. The report lists the changed blocks as ranges,
//! split into erased → written, written → erased and written → rewritten, the highest written
//! block of each side, and every change above a limit (`--above`, default 1178: the highest
//! written block of the first unit's backup, `docs/HARDWARE.md`).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use prisme_g2_backup::sha256::{hex, sha256};

/// The G2's raw block: 64 pages of 2048 + 64 bytes.
pub const RAW_BLOCK: usize = 64 * (2048 + 64);

/// The default limit for "a write above": the highest written block of the first backup.
pub const DEFAULT_ABOVE: u32 = 1178;

/// One side: per block, its SHA-256 (hex), whether it is erased, Linux's bad flag if known.
#[derive(Debug, Clone, Default)]
pub struct Side {
    /// Where it came from.
    pub source: String,
    /// SHA-256 per block.
    pub hashes: Vec<String>,
    /// Erased per block.
    pub erased: Vec<bool>,
    /// Linux's bad flag per block (backup folders only).
    pub bad: Option<Vec<bool>>,
    /// Blocks the backup read with errors or whose passes disagreed (folders only).
    pub unsure: Vec<u32>,
}

/// SHA-256 (hex) of an erased raw block.
pub fn erased_hash() -> String {
    hex(&sha256(&vec![0xFF; RAW_BLOCK]))
}

/// A side from a backup folder's `blocks.tsv` text.
pub fn side_from_tsv(source: &str, text: &str) -> Result<Side, String> {
    let ff = erased_hash();
    let mut s = Side { source: source.into(), bad: Some(Vec::new()), ..Default::default() };
    let mut lines = text.lines();
    let head = lines.next().ok_or("blocks.tsv is empty")?;
    if !head.starts_with("block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2") {
        return Err(format!("{source}: not a backup's blocks.tsv"));
    }
    for (i, l) in lines.filter(|l| !l.trim().is_empty()).enumerate() {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() < 6 || c[0].parse::<usize>() != Ok(i) {
            return Err(format!("{source}: line for block {i} is {l:?}"));
        }
        let h = c[4].to_ascii_lowercase();
        if c[2] != "0" || c[3] != "0" || c[4] != c[5] {
            s.unsure.push(i as u32);
        }
        s.erased.push(h == ff);
        s.hashes.push(h);
        if let Some(b) = s.bad.as_mut() {
            b.push(c[1] != "0");
        }
    }
    Ok(s)
}

/// A side from a raw image.
pub fn side_from_image(path: &Path) -> Result<Side, String> {
    let mut f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let len = f.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len();
    if len == 0 || len % RAW_BLOCK as u64 != 0 {
        return Err(format!("{}: {len} bytes is not a whole number of raw blocks", path.display()));
    }
    let mut s = Side { source: path.display().to_string(), ..Default::default() };
    let mut buf = vec![0u8; RAW_BLOCK];
    for _ in 0..len / RAW_BLOCK as u64 {
        f.read_exact(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
        s.erased.push(buf.iter().all(|&b| b == 0xFF));
        s.hashes.push(hex(&sha256(&buf)));
    }
    Ok(s)
}

/// A side from a folder (its `blocks.tsv`) or an image file.
pub fn load(path: &Path) -> Result<Side, String> {
    if path.is_dir() {
        let t = std::fs::read_to_string(path.join("blocks.tsv"))
            .map_err(|e| format!("{}/blocks.tsv: {e}", path.display()))?;
        side_from_tsv(&path.display().to_string(), &t)
    } else {
        side_from_image(path)
    }
}

/// `[3, 4, 5, 9]` → `3..5, 9`.
pub fn ranges(v: &[u32]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        out.push(if i == j { v[i].to_string() } else { format!("{}..{}", v[i], v[j]) });
        i = j + 1;
    }
    out.join(", ")
}

/// What changed from A to B.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    /// Blocks compared (both sides have them).
    pub blocks: u32,
    /// Erased in A, written in B.
    pub newly_written: Vec<u32>,
    /// Written in A, erased in B.
    pub erased: Vec<u32>,
    /// Written in both, different.
    pub rewritten: Vec<u32>,
    /// Highest written block in A and in B.
    pub highest: (Option<u32>, Option<u32>),
    /// Changed blocks above the limit.
    pub above: Vec<u32>,
    /// Blocks Linux called bad in B but not in A (folders only).
    pub new_bad: Vec<u32>,
}

impl Diff {
    /// Every changed block.
    pub fn changed(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.newly_written.iter().chain(&self.erased).chain(&self.rewritten).copied().collect();
        v.sort_unstable();
        v
    }
}

/// Compare A with B; `above`: the limit for "a write above".
pub fn diff(a: &Side, b: &Side, above: u32) -> Diff {
    let n = a.hashes.len().min(b.hashes.len());
    let mut d = Diff { blocks: n as u32, ..Default::default() };
    for i in 0..n {
        if a.hashes[i] == b.hashes[i] {
            continue;
        }
        let blk = i as u32;
        match (a.erased[i], b.erased[i]) {
            (true, false) => d.newly_written.push(blk),
            (false, true) => d.erased.push(blk),
            _ => d.rewritten.push(blk),
        }
        if blk > above {
            d.above.push(blk);
        }
    }
    // Linux's bad blocks (folders) are not "written": their markers are 0x00 (2018, 3707 on the
    // first unit).
    let hi = |s: &Side| {
        (0..s.erased.len()).rev().find(|&i| !s.erased[i] && !s.bad.as_ref().is_some_and(|b| b[i])).map(|i| i as u32)
    };
    d.highest = (hi(a), hi(b));
    if let (Some(x), Some(y)) = (&a.bad, &b.bad) {
        d.new_bad = (0..n).filter(|&i| y[i] && !x[i]).map(|i| i as u32).collect();
    }
    d
}

/// The report.
pub fn render(a: &Side, b: &Side, d: &Diff, above: u32) -> String {
    let opt = |o: Option<u32>| o.map_or("none".to_string(), |v| v.to_string());
    let mut s = format!(
        "Pr1sme G2 NAND: blocks changed between two backups (read-only)\n  A: {}\n  B: {}\n\n",
        a.source, b.source
    );
    if a.hashes.len() != b.hashes.len() {
        s.push_str(&format!(
            "  WARNING: A has {} blocks, B {}: only the first {} compared\n",
            a.hashes.len(),
            b.hashes.len(),
            d.blocks
        ));
    }
    let changed = d.changed();
    s.push_str(&format!("  blocks compared:            {}\n", d.blocks));
    s.push_str(&format!("  blocks changed:             {} ({})\n", changed.len(), ranges(&changed)));
    s.push_str(&format!("    erased -> written:        {} ({})\n", d.newly_written.len(), ranges(&d.newly_written)));
    s.push_str(&format!("    written -> erased:        {} ({})\n", d.erased.len(), ranges(&d.erased)));
    s.push_str(&format!("    written -> rewritten:     {} ({})\n", d.rewritten.len(), ranges(&d.rewritten)));
    s.push_str(&format!(
        "  highest written block:      A {}, B {}{}\n",
        opt(d.highest.0),
        opt(d.highest.1),
        if a.bad.is_some() && b.bad.is_some() { " (Linux's bad blocks not counted)" } else { "" }
    ));
    s.push_str(&format!(
        "  changes above block {above}:   {}\n",
        if d.above.is_empty() { "NONE".to_string() } else { format!("{} ({})", d.above.len(), ranges(&d.above)) }
    ));
    let boot: Vec<u32> = changed.iter().copied().filter(|b| *b < 77).collect();
    s.push_str(&format!("  changes in the boot area (blocks 0..76): {}\n", ranges(&boot)));
    if a.bad.is_some() && b.bad.is_some() {
        s.push_str(&format!("  newly bad (Linux's table):  {}\n", ranges(&d.new_bad)));
    }
    let mut unsure: Vec<u32> = a.unsure.iter().chain(&b.unsure).copied().collect();
    unsure.sort_unstable();
    unsure.dedup();
    if !unsure.is_empty() {
        s.push_str(&format!(
            "  blocks a backup read with errors or differently (their hashes are less certain): {}\n",
            ranges(&unsure)
        ));
    }
    s.push_str(
        "\nOne pair of backups says only what changed between them, not what HP OS may write later; the\n\
         evidence procedure (docs/pr1sme/install-design.md, section 6) compares several.\n",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(blocks: &[(bool, u8)]) -> Side {
        let ff = erased_hash();
        Side {
            source: "t".into(),
            hashes: blocks.iter().map(|(e, x)| if *e { ff.clone() } else { format!("{x:064x}") }).collect(),
            erased: blocks.iter().map(|(e, _)| *e).collect(),
            bad: None,
            unsure: vec![],
        }
    }

    #[test]
    fn changes_are_classified_and_the_limit_reported() {
        let a = side(&[(false, 1), (true, 0), (false, 2), (true, 0), (false, 3), (true, 0)]);
        let b = side(&[(false, 1), (false, 9), (true, 0), (true, 0), (false, 4), (false, 5)]);
        let d = diff(&a, &b, 3);
        assert_eq!(d.newly_written, vec![1, 5]);
        assert_eq!(d.erased, vec![2]);
        assert_eq!(d.rewritten, vec![4]);
        assert_eq!(d.above, vec![4, 5]);
        assert_eq!(d.highest, (Some(4), Some(5)));
        assert_eq!(d.changed(), vec![1, 2, 4, 5]);
        let r = render(&a, &b, &d, 3);
        assert!(r.contains("blocks changed:             4 (1..2, 4..5)"), "{r}");
        assert!(r.contains("changes above block 3:   2 (4..5)"), "{r}");
        let same = diff(&a, &a, 3);
        assert!(same.changed().is_empty());
        assert!(render(&a, &a, &same, 3).contains("changes above block 3:   NONE"));
    }

    #[test]
    fn ranges_read_well() {
        assert_eq!(ranges(&[]), "none");
        assert_eq!(ranges(&[7]), "7");
        assert_eq!(ranges(&[1, 2, 3, 5, 9, 10]), "1..3, 5, 9..10");
    }

    #[test]
    fn a_backup_folder_and_an_image_give_the_same_side() {
        let d = std::env::temp_dir().join(format!("prisme-g2-layout-diff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut img = vec![0xFFu8; 3 * RAW_BLOCK];
        img[RAW_BLOCK + 5] = 0;
        std::fs::write(d.join("nand-raw.bin"), &img).unwrap();
        let mut tsv =
            "block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote\n".to_string();
        for (i, b) in img.chunks(RAW_BLOCK).enumerate() {
            let h = hex(&sha256(b));
            tsv.push_str(&format!("{i}\t{}\t0\t0\t{h}\t{h}\t\n", u8::from(i == 2)));
        }
        std::fs::write(d.join("blocks.tsv"), tsv).unwrap();
        let a = load(&d).unwrap();
        let b = load(&d.join("nand-raw.bin")).unwrap();
        assert_eq!(a.hashes, b.hashes);
        assert_eq!(a.erased, vec![true, false, true]);
        assert_eq!(a.bad, Some(vec![false, false, true]));
        assert!(diff(&a, &b, 0).changed().is_empty());
        std::fs::write(d.join("short.bin"), &img[..100]).unwrap();
        assert!(load(&d.join("short.bin")).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
