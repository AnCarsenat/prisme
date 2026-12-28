//! Phase 4a of writing Pr1sme to an HP Prime G2: the calculator's side of **installing** the
//! NAND chain-loader (`platform/g2-loader`) and **uninstalling** it (putting blocks 0..3 back
//! from the owner's backup). Both are the same operation: blocks of the boot area (0..3, the
//! four FCB blocks, nothing else) replaced by images the computer sends with their SHA-256.
//!
//! `pr1sme-nandinstall` runs in the install kit (`tools/image/build.sh g2-install`), started by
//! init on the second USB serial port. It reads blocks 0..3 through the read-only whole-chip
//! partition (`/dev/mtd0`) and can write only the partition of blocks 0..3 (`/dev/mtd1`,
//! [`window`]); under it the kernel's `CONFIG_PR1SME_NAND_WRITE_WINDOW` (0..3 in this kit only)
//! refuses any other erase or program.
//!
//! The protocol ([`proto`]) writes only inside a declared plan: `BEGIN 3210` (blocks strictly
//! descending), then one `WRITE b sha256` and its image per block, in that order; a block is
//! erased, checked erased, programmed raw page by page (all-0xFF pages left erased), read back
//! and compared ([`plan::write_block`]); the first failure ends the plan, so the blocks after it
//! (block 0 last) are never touched. The computer (`tools/g2/install`) decides what to write and
//! checks everything again.

pub mod flash;
#[cfg(target_os = "linux")]
pub mod mtd;
pub mod plan;
pub mod proto;
pub mod serve;
pub mod window;
