//! Restoring HP OS on an HP Prime G2 from the owner's backup, **fast** (install-design §10): the
//! whole chip but the boot area's FCB blocks, i.e. blocks 4..4095 ([`window`]): the DBBT, HP's two
//! firmware images and all of HP's storage, so that HP OS starts again exactly as backed up. Blocks
//! 0..3 stay as they are (the loader's: the menu keeps working and its "HP OS" starts HP; or HP's
//! own FCB, after `tools/g2/install/uninstall.sh`, which is the stock calculator).
//!
//! Fast because only what differs is written: the calculator hashes every block of the window
//! (only hashes cross the cable), the computer compares them with the backup's `blocks.tsv`, and
//! sends only the blocks that differ ([`host::decide`]): an erased one in the backup is `ERASE`d (no
//! data sent), a written one `WRITE`n raw. A bad block (Linux's flag in the backup or on the
//! calculator now) is never written, and the kernel refuses to erase one.
//!
//! `pr1sme-hprestore` runs in the HP restore kit (`tools/image/build.sh g2-hprestore`), started by
//! init on the second USB serial port. It reads through the read-only whole-chip partition
//! (`/dev/mtd0`), only blocks of the window, and can write only the window's partition
//! (`/dev/mtd1`); under it the kernel's `CONFIG_PR1SME_NAND_WRITE_WINDOW` (4..4095 in this kit only)
//! refuses any other erase or program. Writes happen only inside a declared plan, ascending, each
//! block erased, checked erased, programmed raw, read back and compared, its neighbours hashed
//! before and after ([`plan::write_block`]); the first failure ends the plan. The computer's side
//! ([`host`], `prisme-g2-hprestore`, `tools/g2/restore/restore-hp.sh`) checks everything again.

pub mod flash;
pub mod host;
#[cfg(target_os = "linux")]
pub mod mtd;
pub mod plan;
pub mod proto;
pub mod serve;
pub mod window;
