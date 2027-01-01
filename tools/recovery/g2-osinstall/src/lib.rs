//! Pr1sme alone in the NAND of an HP Prime G2 (install-design §10.2): its image (U-Boot, Linux,
//! the device tree, the root filesystem; `prisme_g2_loader::osimage`) written from block **77**,
//! every other block of **12..4095** ([`window`]) erased: HP's two firmware images (12..76) and HP
//! OS's storage are gone, so that nothing (no key, 1 at RESET, the ROM's own fallback) can start
//! HP while Pr1sme owns the chip; `tools/g2/restore/restore-hp.sh` puts them back. Blocks 0..11
//! (the loader, the DBBT, HP's unnamed 8..11) are never written. Bad blocks are never written.
//!
//! `pr1sme-osinstall` runs in the Pr1sme install kit (`tools/image/build.sh g2-osinstall`),
//! started by init on the second USB serial port, the HP restore kit's tool with the window
//! 12..4095: it reads through the read-only whole-chip partition (`/dev/mtd0`), only blocks of the
//! window, and can write only the window's partition (`/dev/mtd1`); under it the kernel's
//! `CONFIG_PR1SME_NAND_WRITE_WINDOW` (12..4095 in this kit only) refuses any other erase or
//! program and never erases a bad block. Writes happen only inside a declared plan, ascending,
//! each block erased, checked erased, programmed raw, read back and compared, its neighbours
//! hashed before and after ([`plan::write_block`]). The computer's side ([`image`]: the image
//! built and read back with the menu's own code; [`host`]: the plan per block, the writes, the
//! check; `prisme-g2-osinstall`, `tools/g2/osinstall/install-pr1sme.sh`) checks everything again.

pub mod flash;
pub mod host;
pub mod image;
#[cfg(target_os = "linux")]
pub mod mtd;
pub mod plan;
pub mod proto;
pub mod serve;
pub mod window;
