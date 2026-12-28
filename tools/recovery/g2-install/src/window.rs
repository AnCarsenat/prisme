//! The write window of the install kit: blocks 0..3, the four FCB blocks of the boot area.

use prisme_g2_backup::nand::Geometry;

/// First block that may be erased or programmed. The same numbers are in the install kit's
/// device tree, kernel configuration and kernel patch; `tools/g2/check` refuses a kit where
/// any differs.
pub const WINDOW_FIRST: u32 = 0;
/// Last block that may be erased or programmed.
pub const WINDOW_LAST: u32 = 3;
/// Blocks the tool reads at all (hashes, read-back): the four FCB blocks.
pub const READABLE_BLOCKS: u32 = 4;
/// The window partition's label in the install tree (`/dev/mtd1`).
pub const WINDOW_LABEL: &str = "fcb0-3";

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
    fn the_window_is_blocks_0_to_3() {
        assert!(in_window(&G2, 0));
        assert!(in_window(&G2, 255));
        assert!(!in_window(&G2, 256));
        assert!(!block_in_window(4));
        assert!(block_in_window(0) && block_in_window(3));
    }
}
