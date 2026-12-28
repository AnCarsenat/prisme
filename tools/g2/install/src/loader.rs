//! The loader's boot image, as the boot ROM loads it: built from the loader's ELF file
//! (`platform/g2-loader/firmware`, `tools/g2/install/build-loader.sh`) and its configuration
//! block.
//!
//! | Offset | Content |
//! |---|---|
//! | `0x000` | zero |
//! | `0x400` | IVT: tag `0xD1`, length 32, version `0x41`; entry (the ELF's, `0x00907800`); no DCD; boot data at `0x00907420`; self `0x00907400`; no CSF |
//! | `0x420` | boot data: start `0x00907000`, length (the image, whole pages), no plugin |
//! | `0x440` | the configuration block (`prisme_g2_loader::config`) |
//! | `0x800` | the ELF's one loadable segment (code, read-only data, data) |
//! | | zero up to a whole number of 2048-byte pages, at most [`MAX_PAGES`] |

use prisme_g2_loader::config::{self, Config};

use crate::elf::Elf;

/// Where the ROM puts the image: the start of the on-chip RAM's free area.
pub const BASE: u32 = 0x0090_7000;
/// Where the code starts (the IVT's entry).
pub const ENTRY: u32 = BASE + 0x800;
/// The size budget in NAND: 32 pages (64 KiB), IVT included. (In the on-chip RAM the image,
/// its .bss and its 16 KiB stack must also end below the breadcrumb at 0x00918000: about 26
/// pages for the image; the loader is 9.)
pub const MAX_PAGES: usize = 32;
/// Page size.
pub const PAGE: usize = 2048;
/// The marker of a QEMU test build (`firmware/src/qemu.rs`).
pub const TEST_MARKER: &[u8] = b"P1LD-QEMU-TEST!!";

/// The loader's image and what it is made of.
#[derive(Debug, Clone)]
pub struct LoaderImage {
    /// The bytes, whole pages.
    pub bytes: Vec<u8>,
    /// Pages (N: Firmware1's pages in the new FCB).
    pub pages: u32,
    /// The ELF's code and data bytes.
    pub code: usize,
    /// A QEMU test build.
    pub test_build: bool,
}

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Builds the image. `cfg.own_pages` is set here (to the image's pages). A test build is
/// refused unless `allow_test`.
pub fn build(elf: &Elf, mut cfg: Config, allow_test: bool) -> Result<(LoaderImage, Config), String> {
    if elf.entry != ENTRY {
        return Err(format!("the loader's entry is {:#x}, expected {ENTRY:#x} (link.x)", elf.entry));
    }
    let segs: Vec<_> = elf.segments.iter().filter(|s| s.filesz > 0).collect();
    if segs.len() != 1 || segs[0].paddr != ENTRY {
        return Err(format!(
            "the loader must have one loadable segment at {ENTRY:#x} (link.x PHDRS), found {:?}",
            segs.iter().map(|s| (s.paddr, s.filesz)).collect::<Vec<_>>()
        ));
    }
    let seg = segs[0];
    let end = 0x800 + seg.data.len();
    let pages = end.div_ceil(PAGE);
    if pages > MAX_PAGES {
        return Err(format!("the loader is {pages} pages, over its budget of {MAX_PAGES} (64 KiB)"));
    }
    // .bss (and, in link.x, the stack) must stay below the breadcrumb at 0x00918000.
    let mem_end = u64::from(seg.paddr) + u64::from(seg.memsz);
    if mem_end + 16 * 1024 > 0x0091_8000 {
        return Err(format!("the loader's memory ends at {mem_end:#x}: with its 16 KiB stack, past 0x00918000"));
    }
    let test_build = seg.data.windows(TEST_MARKER.len()).any(|w| w == TEST_MARKER);
    if test_build && !allow_test {
        return Err("this is a QEMU TEST build of the loader (feature qemu-test): refused for the calculator".into());
    }
    let mut b = vec![0u8; pages * PAGE];
    b[0x800..end].copy_from_slice(&seg.data);
    b[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x41]);
    put(&mut b, 0x404, ENTRY);
    put(&mut b, 0x408, 0);
    put(&mut b, 0x40c, 0); // no DCD: the loader needs no DRAM
    put(&mut b, 0x410, BASE + 0x420);
    put(&mut b, 0x414, BASE + 0x400);
    put(&mut b, 0x418, 0); // no CSF
    put(&mut b, 0x41c, 0);
    put(&mut b, 0x420, BASE);
    put(&mut b, 0x424, (pages * PAGE) as u32);
    put(&mut b, 0x428, 0);
    cfg.own_pages = pages as u32;
    cfg.check().map_err(|e| format!("the loader's configuration is refused: {e:?}"))?;
    b[config::OFFSET..config::OFFSET + config::LEN].copy_from_slice(&cfg.encode());
    Ok((LoaderImage { bytes: b, pages: pages as u32, code: seg.data.len(), test_build }, cfg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elf::Segment;

    pub fn cfg() -> Config {
        use prisme_g2_loader::config::{FwRef, HpStart};
        Config {
            page_data: 2048,
            page_spare: 64,
            pages_per_block: 64,
            meta: 36,
            data0: 512,
            datan: 512,
            ecc_t: 4,
            nblocks: 3,
            swap: Some((1992, 4)),
            fw: [FwRef { start: 768, pages: 3918 }, FwRef { start: 4736, pages: 175 }],
            dbbt_start: 256,
            dbbt_copies: 4,
            dbbt_stride: 64,
            hp_start: HpStart::Loader,
            own_pages: 1,
            menu_on_reset: None,
        }
    }

    fn elf(len: usize, entry: u32) -> Elf {
        Elf {
            entry,
            segments: vec![Segment { paddr: ENTRY, filesz: len as u32, memsz: len as u32 + 64, data: vec![0x5a; len] }],
        }
    }

    #[test]
    fn builds_the_header_and_checks_the_budget() {
        let (img, c) = build(&elf(4000, ENTRY), cfg(), false).unwrap();
        assert_eq!(img.pages, 3);
        assert_eq!(c.own_pages, 3);
        let b = &img.bytes;
        assert_eq!(b.len(), 3 * 2048);
        // The headers as the ROM and the layout crate read them.
        let ivt = prisme_g2_layout::structs::Ivt::parse(&b[0x400..]).unwrap();
        assert_eq!(
            (ivt.entry, ivt.self_addr, ivt.boot_data, ivt.dcd, ivt.csf),
            (ENTRY, BASE + 0x400, BASE + 0x420, 0, 0)
        );
        let bd = prisme_g2_layout::structs::BootData::parse(&b[0x420..]).unwrap();
        assert_eq!((bd.start, bd.length, bd.plugin), (BASE, 3 * 2048, 0));
        assert_eq!(Config::decode(&b[0x440..0x4c0]), Ok(c));
        assert!(b[..0x400].iter().all(|x| *x == 0));
        assert!(b[0x800..0x800 + 4000].iter().all(|x| *x == 0x5a));
        // Over budget, wrong entry, a test build.
        assert!(build(&elf(31 * 2048 + 1, ENTRY), cfg(), false).unwrap_err().contains("budget"));
        // 32 pages fit the NAND budget, but not the on-chip RAM below the breadcrumb with .bss
        // and the stack; 24 pages do.
        assert!(build(&elf(31 * 2048, ENTRY), cfg(), false).unwrap_err().contains("0x00918000"));
        assert!(build(&elf(23 * 2048, ENTRY), cfg(), false).is_ok());
        assert!(build(&elf(100, ENTRY + 4), cfg(), false).is_err());
        let mut t = elf(100, ENTRY);
        t.segments[0].data[10..26].copy_from_slice(TEST_MARKER);
        assert!(build(&t, cfg(), false).unwrap_err().contains("TEST"));
        assert!(build(&t, cfg(), true).unwrap().0.test_build);
    }
}
