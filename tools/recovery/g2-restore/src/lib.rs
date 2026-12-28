//! Phase 3 of writing Pr1sme to an HP Prime G2: **prove a restore**, on one block.
//!
//! The owner's backup (`tools/g2/backup`, phase 1) is what makes every later phase reversible,
//! but only once a restore has been seen to work. This crate writes back **block 3** — the
//! fourth copy of the boot ROM's FCB, which the ROM reads only if copies 0, 1 and 2 all fail to
//! decode — from the backup, and checks the result byte for byte. Block 3 already holds exactly
//! the backup's bytes, so the visible effect of a successful run is zero.
//!
//! Two programs share this crate:
//!
//! - **`pr1sme-nandrestore`**, on the calculator (the restore kit's root filesystem, started by
//!   init on the second USB serial port): reads blocks 0..3 through the read-only whole-chip
//!   partition (`/dev/mtd0`) and can write only the block-3 partition (`/dev/mtd1`), and only
//!   [`window::WINDOW_BLOCK`] ([`serve`], [`mtd`]);
//! - **`prisme-g2-restore`**, on the computer (`tools/g2/restore/restore.sh`): takes block 3 out
//!   of the backup, checks it against the backup's `blocks.tsv` ([`backup`]), sends it, and
//!   checks what the calculator reports and reads back ([`host`]).
//!
//! The protocol ([`proto`]) has one request that writes, `RESTORE 3 <sha256>`, followed by the
//! block's image; everything else reads. The kernel under the tool refuses any erase or program
//! outside block 3 on its own (`CONFIG_PR1SME_NAND_WRITE_WINDOW`, `platform/nand/g2-write-window`),
//! and `tools/g2/check` holds the kit and this tool's MTD code to that.

pub mod backup;
pub mod flash;
pub mod host;
#[cfg(target_os = "linux")]
pub mod mtd;
pub mod proto;
pub mod restore;
pub mod serve;
pub mod window;
