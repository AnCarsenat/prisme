//! Read-only backup of the HP Prime G2's NAND (Pr1sme, `tools/g2/backup`, phase 1).
//!
//! Two programs share this crate:
//!
//! - **`pr1sme-nanddump`**, on the calculator (the backup kit's root filesystem): opens the
//!   NAND's MTD device read-only (and refuses a writeable one) and answers the computer's
//!   requests on the second USB serial port ([`serve`], [`mtd`]);
//! - **`prisme-g2-backup`**, on the computer (`tools/g2/backup/backup.sh`): asks for every
//!   block twice, checks every frame and both passes, and writes the backup folder
//!   ([`receive`]).
//!
//! The protocol is in [`proto`]: requests are `HELLO`, `RAW`, `HASH`, `ECC`, `STOP`; there is
//! nothing that writes. The kernel under the reader refuses writes on its own
//! (`CONFIG_PR1SME_NAND_READONLY`, a read-only partition, `tools/g2/check`).

pub mod link;
#[cfg(target_os = "linux")]
pub mod mtd;
pub mod nand;
pub mod port;
pub mod proto;
pub mod receive;
pub mod serve;
pub mod sha256;
