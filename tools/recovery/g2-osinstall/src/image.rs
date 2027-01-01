//! The computer's side: Pr1sme's image for the NAND region (blocks 77..4095,
//! `prisme_g2_loader::osimage`), built from the G2 kit and checked by reading it back with the
//! loader's own code before anything is sent.
//!
//! - [`Kit::read`]: `u-boot-dtb.imx`, `zImage`, `imx6ull-hp-prime-g2-nand.dtb` (the NAND boot tree), `rootfs.cpio.uboot` of
//!   the RAM-boot kit (`tools/image/build.sh g2`, checked by `tools/g2/check.sh` first). U-Boot must
//!   be the one that boots at once after the menu's hand-over (its `pr1sme_nand` command), load at
//!   `osimage::UBOOT_ADDR`, and carry exactly Pr1sme's DRAM set-up as its DCD (the menu image's
//!   DCD already ran it: U-Boot's is not run again).
//! - [`build`]: the header and the stream, every page encoded with HP's FCB layout and our
//!   metadata, across the bad blocks; each page decoded back by the layout crate and by the loader.
//! - [`simulate`]: the menu's `osimage::find_header` and `osimage::load` run over the built chip on
//!   this computer: every part must come back byte for byte, every SHA-256 must hold.

use std::collections::BTreeMap;
use std::path::Path;

use prisme_g2_backup::sha256::sha256;
use prisme_g2_layout::geometry::{decode_page, encode_page, Codes, Geometry};
use prisme_g2_loader::boot::{Memory, Nand, Reader};
use prisme_g2_loader::config::Config;
use prisme_g2_loader::osimage::{self, Header, Kind, Map, Part, KINDS, PPB, SKIP_BYTES};
use prisme_g2_loader::page::{self, DATA, RAW};

/// The kit's files, in the order of the parts.
/// The device tree is the NAND boot's (Pr1sme's storage, blocks 512..4095), not the RAM boot's.
pub const KIT_FILES: [&str; 4] = ["u-boot-dtb.imx", "zImage", "imx6ull-hp-prime-g2-nand.dtb", "rootfs.cpio.uboot"];

/// U-Boot's command that the hand-over runs (board/g2/uboot, `board_late_init`).
pub const UBOOT_NAND_COMMAND: &[u8] = b"pr1sme_nand=";

/// The four parts' bytes (U-Boot's as the ROM would load it: see [`Kit::read`]), and a label.
#[derive(Debug, Clone)]
pub struct Kit {
    pub parts: [Vec<u8>; 4],
    pub label: String,
}

/// A DCD's writes as they would run.
#[derive(Default)]
struct Rec(Vec<(u32, u32)>);
impl prisme_g2_loader::dcd::Bus for Rec {
    fn read(&mut self, _: u32, _: u8) -> u32 {
        0
    }
    fn write(&mut self, addr: u32, _: u8, value: u32) {
        self.0.push((addr, value));
    }
    fn poll_delay(&mut self) {}
}

/// U-Boot's image checked: its headers (`prisme_g2_loader::image::plan`), loaded at
/// [`osimage::UBOOT_ADDR`], its DCD exactly Pr1sme's DRAM set-up, the hand-over command present.
/// Returns its entry.
pub fn check_uboot(imx: &[u8]) -> Result<u32, String> {
    if imx.len() < DATA {
        return Err("u-boot-dtb.imx is shorter than a page".into());
    }
    let plan = prisme_g2_loader::image::plan(&imx[..DATA], osimage::Kind::UBoot.max() / DATA as u32)
        .map_err(|e| format!("u-boot-dtb.imx: its headers: {e:?}"))?;
    if plan.start != osimage::UBOOT_ADDR {
        return Err(format!("u-boot-dtb.imx loads at {:#x}, not {:#x}", plan.start, osimage::UBOOT_ADDR));
    }
    if (plan.entry - plan.start) as usize >= imx.len() {
        return Err("U-Boot's entry is past its file".into());
    }
    let Some((at, len)) = plan.dcd else { return Err("u-boot-dtb.imx has no DCD".into()) };
    let mut rec = Rec::default();
    prisme_g2_loader::dcd::execute(&imx[at..at + len], &mut rec, 1)
        .map_err(|e| format!("u-boot-dtb.imx: its DCD: {e:?}"))?;
    if rec.0 != prisme_g2_loader::display::PRISME_DCD {
        return Err("U-Boot's DCD is not Pr1sme's DRAM set-up (the menu's): not this kit's U-Boot".into());
    }
    if !imx.windows(UBOOT_NAND_COMMAND.len()).any(|w| w == UBOOT_NAND_COMMAND) {
        return Err(
            "this U-Boot has no pr1sme_nand command: it would wait for the computer's USB console. Rebuild the G2 \
             kit (tools/image/build.sh g2) from this branch"
                .into(),
        );
    }
    Ok(plan.entry)
}

impl Kit {
    /// The RAM-boot kit's four files.
    pub fn read(dir: &Path) -> Result<Kit, String> {
        let r = |f: &str| std::fs::read(dir.join(f)).map_err(|e| format!("{}/{f}: {e}", dir.display()));
        let mut uboot = r(KIT_FILES[0])?;
        // U-Boot's `u-boot-dtb.imx` (an SD image) starts with its IVT: the 0x400 bytes before it
        // (the boot device's offset) are not in the file. The ROM loads `start..` from the device's
        // first byte, so the part is the file after 0x400 zero bytes: loaded at the boot data
        // start, the IVT lands at `self` (`check_uboot` holds the two equal).
        if uboot.first() == Some(&0xD1) {
            let mut padded = vec![0u8; prisme_g2_loader::image::IVT_OFFSET];
            padded.extend_from_slice(&uboot);
            uboot = padded;
        }
        let parts = [uboot, r(KIT_FILES[1])?, r(KIT_FILES[2])?, r(KIT_FILES[3])?];
        let label = std::fs::read_to_string(dir.join("KIT-INFO"))
            .ok()
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("source: ").map(str::to_string)))
            .unwrap_or_else(|| "unknown".into());
        Ok(Kit { parts, label })
    }
}

/// The image: the header, and every region block that holds something (raw, 64 pages).
#[derive(Debug, Clone)]
pub struct Image {
    pub header: Header,
    pub blocks: BTreeMap<u32, Vec<u8>>,
}

fn encode(g: &Geometry, codes: &Codes, cfg: &Config, page: u32, payload: &[u8]) -> Result<Vec<u8>, String> {
    let mut p = payload.to_vec();
    p.resize(DATA, 0xFF);
    let raw = encode_page(g, codes, &osimage::meta(page), &p, RAW);
    let d = decode_page(g, codes, &raw);
    if !d.good() || d.corrected() != 0 || d.payload != p {
        return Err(format!("page {page} does not decode back to itself"));
    }
    let mut r: [u8; RAW] = raw.clone().try_into().expect("a raw page");
    let mut out = [0u8; DATA];
    let mut m = [0u8; page::META_MAX];
    let bch = prisme_g2_loader::bch::Bch::new(cfg.ecc_t).ok_or("BCH")?;
    let st = page::decode(&cfg.layout(), &bch, &mut r, &mut out, &mut m);
    if st != page::Status::Clean || out[..] != p[..] || !osimage::meta_ok(&m, page) {
        return Err(format!("the loader's own decoder does not read page {page} back"));
    }
    if raw[DATA] != osimage::MARKER_GOOD {
        return Err(format!("page {page}: the factory marker's byte is not 0xFF"));
    }
    Ok(raw)
}

/// Builds the image of `kit` for a region whose bad blocks are `skip`, with HP's FCB layout (`g`,
/// `cfg`: the backup's FCB, `prisme_g2_install::images::config_from`), and the start with no key
/// `default` (`osimage::SLOT_PR1SME` or `osimage::DEFAULT_MENU`).
pub fn build(kit: &Kit, skip: &[u8; SKIP_BYTES], g: &Geometry, cfg: &Config, default: u32) -> Result<Image, String> {
    let codes = g.codes().map_err(|e| e.0)?;
    let map = Map::good(skip);
    let entry = check_uboot(&kit.parts[0])?;
    let mut parts = [Part { kind: Kind::UBoot, addr: 0, size: 0, first: 0, pages: 0, entry: 0, sha256: [0; 32] }; 4];
    let mut first = 0;
    for (i, k) in KINDS.iter().enumerate() {
        let size = kit.parts[i].len() as u32;
        if size == 0 || size > k.max() {
            return Err(format!("{}: {} bytes, at most {} at {:#x}", KIT_FILES[i], size, k.max(), k.addr()));
        }
        parts[i] = Part {
            kind: *k,
            addr: k.addr(),
            size,
            first,
            pages: osimage::pages_of(size),
            entry: if *k == Kind::UBoot { entry } else { 0 },
            sha256: sha256(&kit.parts[i]),
        };
        first += parts[i].pages;
    }
    if first > map.capacity() {
        return Err(format!("the image needs {first} pages, the region's good blocks hold {}", map.capacity()));
    }
    let mut label = [0u8; 64];
    let l = kit.label.as_bytes();
    label[..l.len().min(63)].copy_from_slice(&l[..l.len().min(63)]);
    let (Some(h0), Some(h1)) = (map.nth(0), map.nth(1)) else { return Err("fewer than two good blocks".into()) };
    let header = Header { header_blocks: [h0, h1], skip: *skip, parts, stream_pages: first, fence: 0, label, default };
    header.check().map_err(|e| format!("the header breaks a rule: {e:?}"))?;
    let mut pages: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let hp = header.encode();
    for b in header.header_blocks {
        pages.insert(b * PPB, encode(g, &codes, cfg, b * PPB, &hp)?);
    }
    let mut cur = map.cursor(0);
    for (i, p) in header.parts.iter().enumerate() {
        for chunk in kit.parts[i].chunks(DATA) {
            let page = cur.next().ok_or("past the region")?;
            pages.insert(page, encode(g, &codes, cfg, page, chunk)?);
        }
        debug_assert_eq!(p.pages, osimage::pages_of(p.size));
    }
    let mut blocks: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    for (page, raw) in pages {
        let b = blocks.entry(page / PPB).or_insert_with(|| vec![0xFF; PPB as usize * RAW]);
        let at = (page % PPB) as usize * RAW;
        b[at..at + RAW].copy_from_slice(&raw);
    }
    Ok(Image { header, blocks })
}

/// A chip read from the image (erased elsewhere).
struct ImageNand<'a>(&'a Image);
impl Nand for ImageNand<'_> {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        match self.0.blocks.get(&(page / PPB)) {
            Some(b) => {
                let at = (page % PPB) as usize * RAW;
                raw.copy_from_slice(&b[at..at + RAW]);
            }
            None => raw.fill(0xFF),
        }
        true
    }
}

/// DRAM as the copies made (address, bytes).
#[derive(Default)]
struct HostDram(BTreeMap<u32, Vec<u8>>);
impl Memory for HostDram {
    fn copy_to(&mut self, addr: u32, data: &[u8]) {
        self.0.insert(addr, data.to_vec());
    }
}
impl HostDram {
    /// `len` bytes from `addr`, as copied (contiguous pieces).
    fn at(&self, addr: u32, len: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        let mut a = addr;
        while out.len() < len {
            match self.0.get(&a) {
                Some(d) => {
                    out.extend_from_slice(d);
                    a += d.len() as u32;
                }
                None => break,
            }
        }
        out.truncate(len);
        out
    }
}

/// The menu's own logic over the image: the header found, every part loaded and checked, byte for
/// byte the kit's. Returns U-Boot's entry.
pub fn simulate(img: &Image, kit: &Kit, cfg: &Config) -> Result<u32, String> {
    let mut r = Reader::new(cfg).ok_or("no reader for this layout")?;
    let mut nand = ImageNand(img);
    let h = osimage::find_header(&mut r, &mut nand).map_err(|e| format!("the menu finds no header: {e:?}"))?;
    if h != img.header {
        return Err("the menu reads another header".into());
    }
    let mut mem = HostDram::default();
    let entry = osimage::load(&h, &mut r, &mut nand, &mut mem, &mut ()).map_err(|e| format!("the menu: {e:?}"))?;
    for (p, want) in h.parts.iter().zip(&kit.parts) {
        if mem.at(p.addr, p.size as usize) != *want {
            return Err(format!("the menu loads the {} differently from the kit's file", p.kind.name()));
        }
    }
    Ok(entry)
}

/// A stand-in for U-Boot's image (tests only: `make-test-kit`, the QEMU test): the headers of the
/// G2 kit's `u-boot-dtb.imx` (IVT at 0x400, loaded at [`osimage::UBOOT_ADDR`], entry 0x1000 into
/// it), Pr1sme's DCD, the hand-over command's name, then `code` at the entry.
pub fn test_uboot(code: &[u8]) -> Vec<u8> {
    let base = osimage::UBOOT_ADDR;
    let mut p = vec![0u8; 0x1000];
    let put = |p: &mut Vec<u8>, at: usize, v: u32| p[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let mut dcd = vec![0xD2, 0, 0, 0x41, 0xCC, 0, 0, 0x04];
    for (a, v) in prisme_g2_loader::display::PRISME_DCD {
        dcd.extend_from_slice(&a.to_be_bytes());
        dcd.extend_from_slice(&v.to_be_bytes());
    }
    let n = dcd.len() as u16;
    dcd[1..3].copy_from_slice(&n.to_be_bytes());
    dcd[5..7].copy_from_slice(&(n - 4).to_be_bytes());
    let len = (0x1000 + code.len()).div_ceil(DATA) * DATA;
    p[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x40]);
    put(&mut p, 0x404, base + 0x1000);
    put(&mut p, 0x40c, base + 0x440);
    put(&mut p, 0x410, base + 0x420);
    put(&mut p, 0x414, base + 0x400);
    put(&mut p, 0x420, base);
    put(&mut p, 0x424, len as u32);
    p[0x440..0x440 + dcd.len()].copy_from_slice(&dcd);
    let at = 0x440 + dcd.len() + 16;
    p[at..at + UBOOT_NAND_COMMAND.len()].copy_from_slice(UBOOT_NAND_COMMAND);
    p.extend_from_slice(code);
    p.resize(len, 0);
    p
}

/// A synthetic kit (tests): [`test_uboot`] with `code`, and patterns for the kernel (300 000
/// bytes), the device tree (26 000) and the root filesystem (`rootfs` bytes).
pub fn test_kit(code: &[u8], rootfs: usize) -> Kit {
    let pat = |n: usize, s: u8| (0..n).map(|i| (i as u8).wrapping_mul(s) ^ (i >> 10) as u8).collect::<Vec<u8>>();
    Kit { parts: [test_uboot(code), pat(300_000, 5), pat(26_000, 7), pat(rootfs, 11)], label: "test".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_and_geo() -> (Geometry, Config) {
        let fcb = prisme_g2_install::synth::fcb_payload(70, 3);
        let f = prisme_g2_layout::structs::Fcb::parse(&fcb).unwrap();
        (
            f.geometry(),
            prisme_g2_install::images::config_from(&f, 4, 64, prisme_g2_loader::config::HpStart::Loader).unwrap(),
        )
    }

    pub fn kit(rootfs: usize) -> Kit {
        let pat = |n: usize, s: u8| (0..n).map(|i| (i as u8).wrapping_mul(s) ^ (i >> 10) as u8).collect::<Vec<u8>>();
        Kit {
            parts: [test_uboot(&pat(3000, 3)), pat(300_000, 5), pat(26_000, 7), pat(rootfs, 11)],
            label: "test".into(),
        }
    }

    #[test]
    fn builds_across_bad_blocks_and_the_menu_reads_it_back() {
        let (g, cfg) = cfg_and_geo();
        let k = kit(1_000_000);
        let mut skip = [0u8; SKIP_BYTES];
        for b in [77u32, 80, 85] {
            let i = (b - osimage::REGION_FIRST) as usize;
            skip[i / 8] |= 1 << (i % 8);
        }
        let img = build(&k, &skip, &g, &cfg, osimage::SLOT_PR1SME).unwrap();
        assert_eq!(img.header.header_blocks, [78, 79]);
        assert!(!img.blocks.contains_key(&80) && !img.blocks.contains_key(&85) && !img.blocks.contains_key(&77));
        assert!(img.blocks.keys().all(|b| *b >= 78));
        assert_eq!(simulate(&img, &k, &cfg), Ok(osimage::UBOOT_ADDR + 0x1000));
        // The factory marker's byte of every page written stays 0xFF.
        for raw in img.blocks.values() {
            for p in raw.chunks(RAW) {
                assert!(p.iter().all(|x| *x == 0xFF) || p[DATA] == 0xFF);
            }
        }
    }

    #[test]
    fn the_kits_uboot_file_starts_with_its_ivt_and_is_padded_as_the_rom_loads_it() {
        let k = kit(5000);
        let dir = std::env::temp_dir().join(format!("osinstall-kit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // As U-Boot's build writes it: the IVT at the file's first byte.
        std::fs::write(dir.join(KIT_FILES[0]), &k.parts[0][0x400..]).unwrap();
        for i in 1..4 {
            std::fs::write(dir.join(KIT_FILES[i]), &k.parts[i]).unwrap();
        }
        let read = Kit::read(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read.parts, k.parts);
        assert_eq!(check_uboot(&read.parts[0]), Ok(osimage::UBOOT_ADDR + 0x1000));
    }

    #[test]
    fn refuses_a_uboot_that_is_not_the_kits() {
        let (g, cfg) = cfg_and_geo();
        let skip = [0u8; SKIP_BYTES];
        let mut k = kit(10_000);
        let at = k.parts[0].windows(UBOOT_NAND_COMMAND.len()).position(|w| w == UBOOT_NAND_COMMAND).unwrap();
        k.parts[0][at] = b'x';
        assert!(build(&k, &skip, &g, &cfg, osimage::SLOT_PR1SME).unwrap_err().contains("pr1sme_nand"));
        let mut k = kit(10_000);
        k.parts[0][0x440 + 8 + 3] ^= 1; // the DCD's first address
        assert!(build(&k, &skip, &g, &cfg, osimage::SLOT_PR1SME).unwrap_err().contains("DCD"));
        let mut k = kit(10_000);
        k.parts[0][0x420] ^= 0x10; // boot data start moved
        assert!(build(&k, &skip, &g, &cfg, osimage::SLOT_PR1SME).is_err());
        let mut k = kit(10_000);
        k.parts[2] = vec![0; (osimage::DTB_MAX + 1) as usize];
        assert!(build(&k, &skip, &g, &cfg, osimage::SLOT_PR1SME).unwrap_err().contains("at most"));
    }
}
