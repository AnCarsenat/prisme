//! The write window of the OS install kit: blocks 3840..4095, Pr1sme's region in the NAND
//! (`prisme_g2_loader::osimage`, install-design §10).

use prisme_g2_backup::nand::Geometry;
use prisme_g2_loader::osimage;

/// First block that may be erased or programmed. The same numbers are in the OS install kit's
/// device tree, kernel configuration and kernel patch; `tools/g2/check` refuses a kit where any
/// differs.
pub const WINDOW_FIRST: u32 = osimage::REGION_FIRST;
/// Last block that may be erased or programmed.
pub const WINDOW_LAST: u32 = osimage::REGION_LAST;
/// The window partition's label in the OS install tree (`/dev/mtd1`).
pub const WINDOW_LABEL: &str = "pr1sme-os";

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
    fn the_window_is_blocks_3840_to_4095() {
        assert_eq!((WINDOW_FIRST, WINDOW_LAST), (3840, 4095));
        assert!(!in_window(&G2, 3840 * 64 - 1));
        assert!(in_window(&G2, 3840 * 64));
        assert!(in_window(&G2, 4096 * 64 - 1));
        assert!(!block_in_window(3839) && !block_in_window(4096) && !block_in_window(0));
        assert!(block_in_window(3840) && block_in_window(4095));
    }
}
