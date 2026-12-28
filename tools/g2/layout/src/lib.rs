//! Read-only analysis of a raw HP Prime G2 NAND image (Pr1sme, `tools/g2/layout`, phase 2 of
//! writing Pr1sme to the calculator).
//!
//! Input: the backup kit's `nand-raw.bin` (`tools/g2/backup`): every page's 2048 data bytes
//! then its 64 spare bytes, as stored. Output: a text report of what the i.MX6ULL boot ROM
//! would see, using only NXP-documented structures:
//!
//! - the **FCB** copies ([`structs::Fcb`]), read with the ROM's FCB layout (BCH40,
//!   [`geometry::Geometry::fcb_imx6ul`]), their fields and whether they agree;
//! - the **DBBT** ([`structs::Dbbt`]) and the bad blocks it lists;
//! - the two boot images' extents and their **IVT / boot data / DCD headers** only
//!   ([`structs::Ivt`]): whether a CSF is present (a signed image) and where the ROM loads
//!   them. Nothing beyond these documented header fields is read (ADR-0003);
//! - the ECC of the boot area re-decoded with the FCB's own layout ([`geometry`], [`bch`]),
//!   next to Linux's layout, which explains the backup's "not correctable" count;
//! - bad blocks: marker bytes explained (an FCB copy, a written page) or not (bad);
//! - a coarse erased/used map of every block.
//!
//! The tool opens the image read-only and writes nothing but its report. `--diff A B`
//! ([`diff`]) compares two backups block by block (phase 4 evidence).

pub mod analysis;
pub mod bch;
pub mod diff;
pub mod flash;
pub mod geometry;
pub mod report;
pub mod structs;

#[cfg(test)]
mod tests;
