//! The owner's backup (`tools/g2/backup`), as the installer uses it: blocks 0..3 raw, each
//! vouched for by `blocks.tsv` (both passes read it without error and agree, and the bytes in
//! `nand-raw.bin` hash to that), and the whole image for the checks of the installed chip.
//! (The folder's `SHA256SUMS` is checked first by `install.sh` / `uninstall.sh`.)

use std::path::Path;

use prisme_g2_backup::nand::Geometry;
use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_restore::backup::{checked_record, parse_blocks_tsv, read_image_block};

use crate::images::BLOCKS;

/// Blocks 0..3 of a backup.
#[derive(Debug, Clone)]
pub struct BootBlocks {
    /// Raw bytes of blocks 0..3.
    pub raw: Vec<Vec<u8>>,
    /// Their SHA-256 (hex), equal to both of the backup's passes.
    pub sha256: Vec<String>,
    /// Linux's in-RAM table called them bad (expected for a stock G2: HP's 0x00 marker byte).
    pub linux_bad: Vec<bool>,
}

/// Takes blocks 0..3 out of the backup folder `dir`.
pub fn boot_blocks(dir: &Path, geo: &Geometry) -> Result<BootBlocks, String> {
    let tsv =
        std::fs::read_to_string(dir.join("blocks.tsv")).map_err(|e| format!("{}/blocks.tsv: {e}", dir.display()))?;
    let records = parse_blocks_tsv(&tsv)?;
    let mut out = BootBlocks { raw: vec![], sha256: vec![], linux_bad: vec![] };
    for b in 0..BLOCKS {
        let rec = checked_record(&records, b)?;
        let raw = read_image_block(&dir.join("nand-raw.bin"), geo, b)?;
        let h = hex(&sha256(&raw));
        if h != rec.sha256.0 {
            return Err(format!("block {b}: nand-raw.bin hashes to {h}, blocks.tsv says {}", rec.sha256.0));
        }
        out.raw.push(raw);
        out.sha256.push(h);
        out.linux_bad.push(rec.bad);
    }
    Ok(out)
}
