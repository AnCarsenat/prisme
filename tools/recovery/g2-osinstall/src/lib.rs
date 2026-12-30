//! Pr1sme in the NAND of an HP Prime G2 (install-design §10), the calculator's side: **writing**
//! Pr1sme into its region (blocks 3840..4095, [`window`]) and **erasing** it back to all 0xFF.
//! Both are the same operation: blocks of the region replaced by raw images the computer sends
//! with their SHA-256 (an all-0xFF image: the block erased and checked erased, nothing programmed).
//!
//! `pr1sme-osinstall` runs in the OS install kit (`tools/image/build.sh g2-osinstall`), started by
//! init on the second USB serial port. It reads through the read-only whole-chip partition
//! (`/dev/mtd0`), only blocks of the region, and can write only the region's partition
//! (`/dev/mtd1`); under it the kernel's `CONFIG_PR1SME_NAND_WRITE_WINDOW` (3840..4095 in this kit
//! only) refuses any other erase or program, and never erases a block its table calls bad.
//!
//! The protocol ([`proto`]) writes only inside a declared plan: `BEGIN first last` (a range of the
//! region), then `WRITE b sha256` and its image for blocks strictly ascending inside it; a block
//! Linux calls bad is refused; each block is erased, checked erased, programmed raw page by page
//! (all-0xFF pages left erased), read back and compared, its neighbours hashed before and after
//! ([`plan::write_block`]); the first failure ends the plan. The computer (`tools/g2/osinstall`)
//! decides what to write, after the evidence gate, and checks everything again.

pub mod flash;
#[cfg(target_os = "linux")]
pub mod mtd;
pub mod plan;
pub mod proto;
pub mod serve;
pub mod window;
