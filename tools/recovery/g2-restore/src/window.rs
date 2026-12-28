//! The write window: the one block this phase may write, and the blocks it must leave alone.

use prisme_g2_backup::nand::Geometry;

/// The only block that may be erased or programmed: block 3, the fourth FCB copy (the boot ROM
/// reads it only if copies 0, 1 and 2 all fail). The same number is in the restore kit's device
/// tree, kernel configuration and kernel patch; `tools/g2/check` refuses a kit where any differs.
pub const WINDOW_BLOCK: u32 = 3;

/// Blocks whose SHA-256 is taken before and after the restore and must not change: the three
/// other FCB copies.
pub const GUARD_BLOCKS: [u32; 3] = [0, 1, 2];

/// Blocks the tool reads at all (hashes, read-back): the four FCB blocks.
pub const READABLE_BLOCKS: u32 = 4;

/// The partition label of the writeable window in the device tree (`/dev/mtd1`).
pub const WINDOW_LABEL: &str = "fcb3";

/// The pages of the window, in the whole chip.
pub fn window_pages(geo: &Geometry) -> std::ops::Range<u32> {
    let ppb = geo.pages_per_block();
    WINDOW_BLOCK * ppb..(WINDOW_BLOCK + 1) * ppb
}

/// `page` (in the whole chip) is in the window.
pub fn in_window(geo: &Geometry, page: u32) -> bool {
    window_pages(geo).contains(&page)
}

/// A raw page that is all 0xFF, data and spare: a NAND writer leaves it erased (never programs
/// it), so its spare area stays free for the chip's own use and the page reads as erased.
pub fn is_erased(raw_page: &[u8]) -> bool {
    raw_page.iter().all(|&b| b == 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_g2_backup::nand::G2;

    #[test]
    fn the_window_is_block_3_alone() {
        assert_eq!(window_pages(&G2), 192..256);
        assert!(!in_window(&G2, 191));
        assert!(in_window(&G2, 192));
        assert!(in_window(&G2, 255));
        assert!(!in_window(&G2, 256));
        assert!(!GUARD_BLOCKS.contains(&WINDOW_BLOCK));
        assert!(is_erased(&[0xFF; 2112]));
        let mut p = [0xFF; 2112];
        p[2048] = 0x00;
        assert!(!is_erased(&p));
    }
}
