//! Phase 4a of writing Pr1sme to an HP Prime G2, the computer's side (`tools/g2/install`).
//!
//! - [`loader`]: the loader's boot image from its ELF file (`platform/g2-loader/firmware`): the
//!   IVT, boot data and configuration block (from HP's FCB), the size budget (32 pages);
//! - [`fcb`]: the new FCB: HP's with four fields changed (Firmware 1 = the loader in the FCB's
//!   own block, Firmware 2 = HP's firmware 1), checksum recomputed, BCH40-encoded like HP's;
//! - [`images`]: blocks 0..3 as they will be, checked by decoding them again: the whole chip
//!   after the install analysed with `tools/g2/layout`, and the loader's own logic run over it;
//! - [`backup`], [`classify`], [`session`]: the backup's blocks 0..3, what the calculator holds
//!   now, the conversation with `pr1sme-nandinstall` (`tools/recovery/g2-install`) around the one
//!   write step, for both install and uninstall;
//! - [`synth`]: synthetic chips for the tests (never HP's bytes).
//!
//! Nothing here writes a device by itself: the writes are the calculator's, inside the install
//! kit's window (blocks 0..3), after the owner's typed confirmation (`install.sh`,
//! `uninstall.sh`).

pub mod backup;
pub mod classify;
pub mod elf;
pub mod fcb;
pub mod images;
pub mod loader;
pub mod session;
pub mod synth;
