//! The write window of the Pr1sme install kit: blocks 12..4095: HP's two firmware images (12..76,
//! only erased: nothing can start HP while Pr1sme owns the chip) and Pr1sme's region
//! (77..4095, `prisme_g2_loader::osimage`, install-design §10.2). Blocks 0..11 (the loader, the
//! DBBT, HP's blocks 8..11 that no FCB names) are never written here.

use prisme_g2_backup::nand::Geometry;

/// First block that may be erased or programmed. The same numbers are in the HP restore kit's
/// device tree, kernel configuration and kernel patch; `tools/g2/check` refuses a kit where any
/// differs.
pub const WINDOW_FIRST: u32 = 12;
/// Last block that may be erased or programmed (the G2's chip: 4096 blocks).
pub const WINDOW_LAST: u32 = 4095;
/// The window partition's label in the Pr1sme install tree (`/dev/mtd1`).
pub const WINDOW_LABEL: &str = "pr1sme-os";

/// First block of Pr1sme's storage (install-design §10.5): the G2 kit's UBI partition, blocks
/// `STORAGE_FIRST..=WINDOW_LAST`, where the apps' files live after a NAND boot. The image must end
/// before it (refused otherwise); the install keeps it when it holds Pr1sme's storage, or erases it
/// (`--storage`, [`crate::host::Storage`]). The G2 kit's device tree, kernel window and patch have
/// the same number; `tools/g2/check` refuses a kit where any differs.
pub const STORAGE_FIRST: u32 = 512;

// The image's room (77..511): about 54 MiB, twice today's image with Doom.
const _: () = assert!(prisme_g2_loader::osimage::REGION_FIRST + 400 < STORAGE_FIRST);
const _: () = assert!(STORAGE_FIRST < WINDOW_LAST);

/// `block` is in Pr1sme's storage.
pub fn in_storage(block: u32) -> bool {
    (STORAGE_FIRST..=WINDOW_LAST).contains(&block)
}

// The window holds Pr1sme's region (its image is written from REGION_FIRST on).
const _: () = assert!(WINDOW_FIRST < prisme_g2_loader::osimage::REGION_FIRST);

/// `block` is in the window.
pub fn block_in_window(block: u32) -> bool {
    (WINDOW_FIRST..=WINDOW_LAST).contains(&block)
}

/// `page` (in the whole chip) is in the window.
pub fn in_window(geo: &Geometry, page: u32) -> bool {
    let ppb = geo.pages_per_block();
    ppb != 0 && block_in_window(page / ppb)
}

/// A raw page that is all 0xFF, data and spare: left erased, never programmed.
pub fn is_erased(raw_page: &[u8]) -> bool {
    raw_page.iter().all(|&b| b == 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_g2_backup::nand::G2;

    #[test]
    fn the_window_is_blocks_12_to_4095() {
        assert_eq!(WINDOW_LAST, prisme_g2_loader::osimage::REGION_LAST);
        assert!(!in_window(&G2, 12 * 64 - 1));
        assert!(in_window(&G2, 12 * 64));
        assert!(in_window(&G2, 4096 * 64 - 1));
        assert!(!block_in_window(0) && !block_in_window(11) && !block_in_window(4096));
        assert!(block_in_window(12) && block_in_window(76) && block_in_window(4095));
        assert!(!in_storage(511) && in_storage(512) && in_storage(4095) && !in_storage(4096));
    }
}
