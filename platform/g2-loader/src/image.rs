//! The documented headers of an i.MX boot image, checked the way the loader needs them before
//! it runs anything: the IVT (image vector table), the boot data and the DCD header (i.MX6ULL
//! reference manual, "Program image"; U-Boot `include/imximage.h`). Nothing beyond these
//! header fields is read (ADR-0003); HP's values are checked against fixed rules and never kept
//! or reported.
//!
//! The rules, for an image whose first page holds its IVT at [`IVT_OFFSET`]:
//! - IVT: tag `0xD1`, length 32, version `0x40..=0x43`; **no CSF** (a signed image is left to
//!   the ROM, which can authenticate it); `self` = boot data `start` + `0x400` (the IVT sits at
//!   that offset of the image the ROM copies to `start`);
//! - the boot data and the DCD lie in the first page; no plugin;
//! - `start .. start + length` inside DRAM (`0x8000_0000 .. 0x9000_0000`), at most the
//!   firmware's pages, at least one page; the entry inside it;
//! - the DCD (if any): tag `0xD2`, version `0x40` or `0x41`, its length inside the page.

/// Offset of the IVT in a NAND boot image's first page (`FLASH_OFFSET_STANDARD`).
pub const IVT_OFFSET: usize = 0x400;
/// DRAM on the G2: 256 MiB at `0x8000_0000`.
pub const DRAM_START: u32 = 0x8000_0000;
/// End of DRAM (exclusive).
pub const DRAM_END: u64 = 0x9000_0000;

/// Why a boot image was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    NoIvt,
    Signed,
    SelfAddress,
    BootData,
    Plugin,
    Length,
    Destination,
    Entry,
    DcdHeader,
}

/// What the loader takes from the headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// Where the image's first byte goes.
    pub start: u32,
    /// Bytes to copy.
    pub length: u32,
    /// Where to jump.
    pub entry: u32,
    /// The DCD's byte range in the first page (header included), if any.
    pub dcd: Option<(usize, usize)>,
}

fn le32(b: &[u8], at: usize) -> u32 {
    // One bounds check, not four (the first stage's 9 pages).
    let w: [u8; 4] = b[at..at + 4].try_into().unwrap_or([0; 4]);
    u32::from_le_bytes(w)
}

/// Checks the headers in `page` (the image's first page, `page.len()` bytes) for an image of at
/// most `max_pages` pages of `page.len()` bytes.
pub fn plan(page: &[u8], max_pages: u32) -> Result<Plan, ImageError> {
    let n = page.len();
    let i = IVT_OFFSET;
    if n < i + 32 || page[i] != 0xD1 || page[i + 1] != 0 || page[i + 2] != 0x20 || page[i + 3] & !3 != 0x40 {
        return Err(ImageError::NoIvt);
    }
    let entry = le32(page, i + 4);
    let dcd = le32(page, i + 12);
    let boot_data = le32(page, i + 16);
    let self_addr = le32(page, i + 20);
    let csf = le32(page, i + 24);
    if csf != 0 {
        return Err(ImageError::Signed);
    }
    // Offsets from the IVT of what it points at, inside the first page.
    let off = |addr: u32, need: usize| -> Option<usize> {
        let o = addr.checked_sub(self_addr)? as usize;
        (o >= 32 && i + o + need <= n).then_some(i + o)
    };
    let bd = off(boot_data, 12).ok_or(ImageError::BootData)?;
    let start = le32(page, bd);
    let length = le32(page, bd + 4);
    let plugin = le32(page, bd + 8);
    if plugin != 0 {
        return Err(ImageError::Plugin);
    }
    if start.checked_add(IVT_OFFSET as u32) != Some(self_addr) {
        return Err(ImageError::SelfAddress);
    }
    if (length as usize) < n || u64::from(length) > u64::from(max_pages) * n as u64 {
        return Err(ImageError::Length);
    }
    if start < DRAM_START || u64::from(start) + u64::from(length) > DRAM_END {
        return Err(ImageError::Destination);
    }
    if entry < start || u64::from(entry) >= u64::from(start) + u64::from(length) {
        return Err(ImageError::Entry);
    }
    let dcd = if dcd == 0 {
        None
    } else {
        let d = off(dcd, 4).ok_or(ImageError::DcdHeader)?;
        let len = u16::from_be_bytes([page[d + 1], page[d + 2]]) as usize;
        if page[d] != 0xD2 || page[d + 3] & !1 != 0x40 || len < 4 || d + len > n {
            return Err(ImageError::DcdHeader);
        }
        Some((d, len))
    };
    Ok(Plan { start, length, entry, dcd })
}

/// Pages an image of `length` bytes occupies (`page` bytes each).
pub fn pages_of(length: u32, page: usize) -> u32 {
    (length as usize).div_ceil(page) as u32
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A first page shaped like HP's (HARDWARE.md: IVT at 0x400, loads at 0x80000000, DCD at
    /// +0x40; the entry here 0x80000800, inside even a one-page test image) with a DCD of `dcd`
    /// (header included) and `length` bytes.
    pub fn first_page(length: u32, dcd: &[u8]) -> Vec<u8> {
        let mut p = vec![0u8; 2048];
        let put = |p: &mut Vec<u8>, at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
        p[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x41]);
        put(&mut p, 0x404, 0x8000_0800);
        put(&mut p, 0x40c, if dcd.is_empty() { 0 } else { 0x8000_0440 });
        put(&mut p, 0x410, 0x8000_0420);
        put(&mut p, 0x414, 0x8000_0400);
        put(&mut p, 0x420, 0x8000_0000);
        put(&mut p, 0x424, length);
        p[0x440..0x440 + dcd.len()].copy_from_slice(dcd);
        p
    }

    #[test]
    fn accepts_an_hp_shaped_header() {
        let dcd = [0xD2, 0x00, 0x04, 0x41];
        let p = first_page(3 * 2048 + 100, &dcd);
        let pl = plan(&p, 4).unwrap();
        assert_eq!(pl, Plan { start: 0x8000_0000, length: 3 * 2048 + 100, entry: 0x8000_0800, dcd: Some((0x440, 4)) });
        assert_eq!(pages_of(pl.length, 2048), 4);
        assert_eq!(plan(&first_page(4096, &[]), 4).unwrap().dcd, None);
    }

    #[test]
    fn refusals() {
        let dcd = [0xD2, 0x00, 0x04, 0x41];
        let good = first_page(8192, &dcd);
        let with = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut p = good.clone();
            f(&mut p);
            plan(&p, 4)
        };
        let put = |p: &mut Vec<u8>, at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
        assert_eq!(with(&|p| p[0x400] = 0xD0), Err(ImageError::NoIvt));
        assert_eq!(with(&|p| p[0x402] = 0x21), Err(ImageError::NoIvt));
        assert_eq!(with(&|p| put(p, 0x418, 0x8000_1000)), Err(ImageError::Signed));
        assert_eq!(with(&|p| put(p, 0x428, 1)), Err(ImageError::Plugin));
        assert_eq!(with(&|p| put(p, 0x410, 0x8000_2000)), Err(ImageError::BootData));
        assert_eq!(with(&|p| put(p, 0x420, 0x8000_1000)), Err(ImageError::SelfAddress));
        assert_eq!(with(&|p| put(p, 0x424, 4 * 2048 + 1)), Err(ImageError::Length));
        assert_eq!(with(&|p| put(p, 0x424, 100)), Err(ImageError::Length));
        assert_eq!(with(&|p| put(p, 0x404, 0x8000_3000)), Err(ImageError::Entry));
        assert_eq!(with(&|p| p[0x440] = 0xD3), Err(ImageError::DcdHeader));
        assert_eq!(with(&|p| p[0x441] = 0x10), Err(ImageError::DcdHeader));
        // An image that would land in the on-chip RAM (over the loader) or past DRAM.
        let mut p = first_page(8192, &dcd);
        for (at, v) in [(0x420, 0x0090_0000u32), (0x414, 0x0090_0400), (0x410, 0x0090_0420), (0x404, 0x0090_2000)] {
            put(&mut p, at, v);
        }
        put(&mut p, 0x40c, 0x0090_0440);
        assert_eq!(plan(&p, 4), Err(ImageError::Destination));
        let mut p = first_page(8192, &dcd);
        for (at, v) in [(0x420, 0x8fff_f000u32), (0x414, 0x8fff_f400), (0x410, 0x8fff_f420), (0x404, 0x8fff_f800)] {
            put(&mut p, at, v);
        }
        put(&mut p, 0x40c, 0x8fff_f440);
        assert_eq!(plan(&p, 4), Err(ImageError::Destination));
    }
}
