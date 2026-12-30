//! The write window of the Pr1sme install kit: blocks 77..4095, Pr1sme's region
//! (`prisme_g2_loader::osimage`, install-design §10.2): everything after HP's boot area and
//! firmware copies (0..76, never written here).

use prisme_g2_backup::nand::Geometry;

/// First block that may be erased or programmed. The same numbers are in the HP restore kit's
/// device tree, kernel configuration and kernel patch; `tools/g2/check` refuses a kit where any
/// differs.
pub const WINDOW_FIRST: u32 = 77;
/// Last block that may be erased or programmed (the G2's chip: 4096 blocks).
pub const WINDOW_LAST: u32 = 4095;
/// The window partition's label in the Pr1sme install tree (`/dev/mtd1`).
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
    fn the_window_is_blocks_77_to_4095() {
        assert_eq!(WINDOW_FIRST, prisme_g2_loader::osimage::REGION_FIRST);
        assert_eq!(WINDOW_LAST, prisme_g2_loader::osimage::REGION_LAST);
        assert!(!in_window(&G2, 77 * 64 - 1));
        assert!(in_window(&G2, 77 * 64));
        assert!(in_window(&G2, 4096 * 64 - 1));
        assert!(!block_in_window(0) && !block_in_window(76) && !block_in_window(4096));
        assert!(block_in_window(77) && block_in_window(4095));
    }
}
