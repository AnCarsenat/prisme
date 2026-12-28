//! The computer's side: a block out of the owner's backup folder (`tools/g2/backup`), checked
//! against the backup's own per-block record before anything is sent.
//!
//! `blocks.tsv` holds, per block, Linux's bad flag, the read errors of both passes and the
//! SHA-256 of both passes. A block is usable only if both passes read it without error and
//! agree, and the bytes in `nand-raw.bin` hash to that value. (`restore.sh` checks the folder's
//! `SHA256SUMS` first.)

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::sha256::{hex, sha256};

/// One line of `blocks.tsv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockRecord {
    /// Block number.
    pub block: u32,
    /// Linux's in-RAM table called it bad (blocks 0..3 of a stock G2: HP's 0x00 marker byte).
    pub bad: bool,
    /// Pages that could not be read, pass 1 and pass 2.
    pub read_errors: (u32, u32),
    /// SHA-256 of pass 1 and pass 2 (hex).
    pub sha256: (String, String),
}

/// Parse `blocks.tsv`.
pub fn parse_blocks_tsv(text: &str) -> Result<Vec<BlockRecord>, String> {
    let mut lines = text.lines();
    let head = lines.next().ok_or("blocks.tsv is empty")?;
    let want = ["block", "bad", "read_errors_pass1", "read_errors_pass2", "sha256_pass1", "sha256_pass2"];
    let cols: Vec<&str> = head.split('\t').collect();
    if cols.len() < want.len() || cols[..want.len()] != want {
        return Err(format!("blocks.tsv: unexpected header {head:?}"));
    }
    let mut out = Vec::new();
    for (i, l) in lines.enumerate() {
        if l.trim().is_empty() {
            continue;
        }
        let c: Vec<&str> = l.split('\t').collect();
        let bad_line = || format!("blocks.tsv line {}: {l:?}", i + 2);
        if c.len() < 6 {
            return Err(bad_line());
        }
        let num = |s: &str| s.parse::<u32>().map_err(|_| bad_line());
        let sha = |s: &str| {
            if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                Ok(s.to_ascii_lowercase())
            } else {
                Err(bad_line())
            }
        };
        out.push(BlockRecord {
            block: num(c[0])?,
            bad: num(c[1])? != 0,
            read_errors: (num(c[2])?, num(c[3])?),
            sha256: (sha(c[4])?, sha(c[5])?),
        });
    }
    Ok(out)
}

/// The record of `block`, refused unless both passes read it cleanly and agree.
pub fn checked_record(records: &[BlockRecord], block: u32) -> Result<&BlockRecord, String> {
    let r = records.iter().find(|r| r.block == block).ok_or(format!("blocks.tsv has no line for block {block}"))?;
    if r.read_errors != (0, 0) {
        return Err(format!(
            "block {block}: the backup read it with errors (pass 1: {}, pass 2: {} pages): not a trustworthy copy",
            r.read_errors.0, r.read_errors.1
        ));
    }
    if r.sha256.0 != r.sha256.1 {
        return Err(format!("block {block}: the backup's two reads disagree ({} / {})", r.sha256.0, r.sha256.1));
    }
    Ok(r)
}

/// Read `block`'s raw bytes from the image `nand-raw.bin` (the G2 geometry, or `geo`).
pub fn read_image_block(image: &Path, geo: &Geometry, block: u32) -> Result<Vec<u8>, String> {
    let mut f = File::open(image).map_err(|e| format!("{}: {e}", image.display()))?;
    let len = f.metadata().map_err(|e| format!("{}: {e}", image.display()))?.len();
    let want = geo.raw_block() as u64 * u64::from(geo.blocks());
    if len != want {
        return Err(format!("{}: {len} bytes, a whole raw chip is {want}", image.display()));
    }
    let mut buf = vec![0u8; geo.raw_block()];
    f.seek(SeekFrom::Start(u64::from(block) * geo.raw_block() as u64))
        .and_then(|_| f.read_exact(&mut buf))
        .map_err(|e| format!("{}: {e}", image.display()))?;
    Ok(buf)
}

/// What [`extract`] found.
#[derive(Debug, Clone)]
pub struct Extracted {
    /// The block's raw image.
    pub image: Vec<u8>,
    /// Its SHA-256 (hex), equal to both of the backup's passes.
    pub sha256: String,
    /// The backup's records of blocks 0..3 (to compare with what the calculator reads now).
    pub fcb_records: Vec<BlockRecord>,
}

/// Take `block` out of the backup folder `dir`: `blocks.tsv` must vouch for it (both passes,
/// no read error) and the bytes in `nand-raw.bin` must hash to that.
pub fn extract(dir: &Path, geo: &Geometry, block: u32) -> Result<Extracted, String> {
    let tsv =
        std::fs::read_to_string(dir.join("blocks.tsv")).map_err(|e| format!("{}/blocks.tsv: {e}", dir.display()))?;
    let records = parse_blocks_tsv(&tsv)?;
    let rec = checked_record(&records, block)?.clone();
    let image = read_image_block(&dir.join("nand-raw.bin"), geo, block)?;
    let h = hex(&sha256(&image));
    if h != rec.sha256.0 {
        return Err(format!(
            "block {block}: nand-raw.bin hashes to {h}, blocks.tsv says {}: the image does not match its record",
            rec.sha256.0
        ));
    }
    let mut fcb_records = Vec::new();
    for b in 0..crate::window::READABLE_BLOCKS {
        fcb_records.push(checked_record(&records, b)?.clone());
    }
    Ok(Extracted { image, sha256: h, fcb_records })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_must_be_clean_and_agree() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let tsv = format!(
            "block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote\n\
             0\t1\t0\t0\t{a}\t{a}\t\n1\t0\t1\t0\t{a}\t{a}\t\n2\t0\t0\t0\t{a}\t{b}\tflaky\n"
        );
        let r = parse_blocks_tsv(&tsv).unwrap();
        assert!(r[0].bad);
        assert!(checked_record(&r, 0).is_ok());
        assert!(checked_record(&r, 1).unwrap_err().contains("with errors"));
        assert!(checked_record(&r, 2).unwrap_err().contains("disagree"));
        assert!(checked_record(&r, 3).unwrap_err().contains("no line"));
        assert!(parse_blocks_tsv("x\ty\n").is_err());
        assert!(parse_blocks_tsv(&tsv.replace(&a, "zz")).is_err());
    }
}
