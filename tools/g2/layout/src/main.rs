//! `prisme-g2-layout IMAGE [--manifest manifest.txt] [--linux-blocks N]`: the phase-2 report
//! of a raw G2 NAND image. Read-only; prints the report on standard output.

use std::path::PathBuf;
use std::process::ExitCode;

use prisme_g2_layout::analysis::analyse;
use prisme_g2_layout::flash::{Chip, FileFlash};
use prisme_g2_layout::report::render;

fn usage() -> ExitCode {
    eprintln!(
        "usage: prisme-g2-layout IMAGE [--manifest MANIFEST] [--linux-blocks N]\n\
         \n\
         Reads a raw NAND image (2048 + 64 bytes per page, 64 pages per block, as the backup kit\n\
         writes nand-raw.bin) and prints the boot ROM's structures, the ECC of the boot area,\n\
         bad blocks and an erased/used map. Read-only. --manifest: the backup's manifest.txt,\n\
         for Linux's bad-block list. --linux-blocks: blocks to decode with Linux's layout too\n\
         (default 32, as the backup)."
    );
    ExitCode::from(2)
}

/// Linux's bad-block list from a backup manifest: the first `bad_blocks=` line.
fn manifest_bad(text: &str) -> Option<Vec<u32>> {
    let line = text.lines().find_map(|l| l.strip_prefix("bad_blocks="))?;
    let inner = line.trim().trim_start_matches('[').trim_end_matches(']');
    if inner.is_empty() || inner == "none" {
        return Some(Vec::new());
    }
    inner.split(',').map(|s| s.trim().parse().ok()).collect()
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut image: Option<PathBuf> = None;
    let mut manifest: Option<PathBuf> = None;
    let mut linux_blocks = 32u32;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--manifest" => match args.next() {
                Some(m) => manifest = Some(m.into()),
                None => return usage(),
            },
            "--linux-blocks" => match args.next().and_then(|n| n.parse().ok()) {
                Some(n) => linux_blocks = n,
                None => return usage(),
            },
            "-h" | "--help" => return usage(),
            _ if image.is_none() && !a.starts_with('-') => image = Some(a.into()),
            _ => return usage(),
        }
    }
    let Some(image) = image else { return usage() };
    let linux_bad = match &manifest {
        None => None,
        Some(m) => match std::fs::read_to_string(m) {
            Ok(t) => manifest_bad(&t),
            Err(e) => {
                eprintln!("prisme-g2-layout: {}: {e}", m.display());
                return ExitCode::FAILURE;
            }
        },
    };
    let mut flash = match FileFlash::open(&image, Chip::g2(0)) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("prisme-g2-layout: {}: {e}", image.display());
            return ExitCode::FAILURE;
        }
    };
    match analyse(&mut flash, linux_blocks) {
        Ok(a) => {
            print!("{}", render(&a, linux_bad.as_deref()));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("prisme-g2-layout: {}: {e}", image.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::manifest_bad;

    #[test]
    fn manifest_lists() {
        assert_eq!(manifest_bad("x=1\nbad_blocks=0,1,2018\nbad_blocks=[9]\n"), Some(vec![0, 1, 2018]));
        assert_eq!(manifest_bad("bad_blocks=[7, 8]"), Some(vec![7, 8]));
        assert_eq!(manifest_bad("bad_blocks=none"), Some(vec![]));
        assert_eq!(manifest_bad("nothing"), None);
    }
}
