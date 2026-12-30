//! Pr1sme in the NAND (install-design §10): the layout of the **region** that holds Pr1sme's
//! U-Boot, kernel, device tree and root filesystem, and how the boot menu loads them.
//!
//! **The region**: blocks [`REGION_FIRST`]..=[`REGION_LAST`] (3840..4095, 256 blocks = 32 MiB, the
//! top of the chip, clear of the stock bad block 3707), claimed only after the evidence gate
//! (`tools/g2/osinstall`: every block of it erased, or bad, in every backup; no HP write at or
//! above it). The installer writes nothing else; uninstalling erases it back to all 0xFF.
//!
//! **Pages**: written with HP's FCB layout (BCH4 over GF(2^13), 36 metadata bytes, the bad-block
//! marker swap), the layout the loader reads everything with ([`crate::page`]); the computer
//! encodes (`tools/g2/layout`'s encoder), the install kit writes the raw pages, the menu decodes
//! with this crate: the same code on both sides of the swap, the ROM never involved. The 36
//! metadata bytes of every page are ours ([`meta`]): byte 0 is what lands on the raw spare byte
//! 2048, the factory bad-block marker's position ([`MARKER_GOOD`] = 0xFF: never "bad" to anyone);
//! bytes 1..5 [`META_SIG`]; bytes 5..9 the page's own number (a page read from the wrong address
//! is refused); the rest 0xFF. (Keeping byte 0 ours is what a later *fence* needs: writing 0x00
//! there in pages 0 and 1 of the region's blocks would make them factory-bad to a reader that
//! honours markers; not done, [`Header::fence`] is 0.)
//!
//! **Blocks**: the bad ones are skipped ([`Header::skip`], a bitmap of the region: the backups'
//! DBBT, factory markers and Linux's bad flags, and the install kit's own table). The first two
//! good blocks hold the header ([`Header`], page 0 of each, two copies); the following good blocks
//! hold the **stream**: the parts one after another, each from a fresh page:
//!
//! | Part | Where it goes | What |
//! |---|---|---|
//! | U-Boot | its boot data start ([`UBOOT_ADDR`]), entry from its IVT | `u-boot-dtb.imx` of the G2 kit, whole (its DCD is Pr1sme's DRAM set-up, already run by the menu's own DCD) |
//! | kernel | [`KERNEL_ADDR`] | `zImage` |
//! | device tree | [`DTB_ADDR`] | `imx6ull-hp-prime-g2.dtb` |
//! | root filesystem | [`INITRD_ADDR`] | `rootfs.cpio.uboot` (U-Boot's `bootz` checks its CRC32 again) |
//!
//! The addresses are U-Boot's `kernel_addr_r`, `fdt_addr_r`, `ramdisk_addr_r` and the RAM boot's
//! (`tools/g2/ramboot/ramboot.uu`; a test holds them equal): U-Boot then boots exactly as after a
//! RAM boot. Each part's SHA-256 is in the header, and the header's own SHA-256 closes it.

use crate::boot::{Memory, Nand, Reader};
use crate::page::{Status, DATA};
use crate::sha256::{sha256, Sha256};

/// The region's first block.
pub const REGION_FIRST: u32 = 3840;
/// Its last block.
pub const REGION_LAST: u32 = 4095;
/// Blocks in the region.
pub const REGION_BLOCKS: usize = (REGION_LAST - REGION_FIRST + 1) as usize;
/// Pages per block (the G2's chip).
pub const PPB: u32 = 64;
/// `"P1OS"` as a little-endian word: the header's magic.
pub const MAGIC: u32 = u32::from_le_bytes(*b"P1OS");
/// Format version.
pub const VERSION: u32 = 1;
/// The header's length (one page's payload).
pub const HEADER_BYTES: usize = DATA;
/// Where the header's own SHA-256 is (over the bytes before it).
pub const HEADER_HASH_AT: usize = HEADER_BYTES - 32;
/// How many of the region's first blocks the menu looks in for a header (bad blocks may push the
/// first two good ones up).
pub const HEADER_SEARCH: u32 = 16;
/// Metadata bytes 1..5 of every page of the region: ours.
pub const META_SIG: [u8; 4] = *b"P1OS";
/// Metadata byte 0 (raw spare byte 2048, the factory marker's position): good.
pub const MARKER_GOOD: u8 = 0xFF;
/// The metadata bytes of the FCB layout (HP's FCB: 36).
pub const META_BYTES: usize = 36;

/// Where U-Boot's image goes: its boot data start (the IVT's `self` - 0x400).
pub const UBOOT_ADDR: u32 = 0x877F_F000;
/// The kernel (`kernel_addr_r`).
pub const KERNEL_ADDR: u32 = 0x8080_0000;
/// The device tree (`fdt_addr_r`).
pub const DTB_ADDR: u32 = 0x8300_0000;
/// The root filesystem (`ramdisk_addr_r`).
pub const INITRD_ADDR: u32 = 0x8800_0000;
/// Nothing is loaded at or above this (the boot menu's image, `boot::MENU_BASE`).
pub const LOAD_END: u32 = crate::boot::MENU_BASE;
/// The device tree's largest size.
pub const DTB_MAX: u32 = 1 << 20;

/// The U-Boot hand-over: the menu puts these in breadcrumb words 4 and 5 (`SRC_GPR7`, `SRC_GPR8`)
/// before jumping to U-Boot; U-Boot's board code (`mx6ull_prime.c`, `board_late_init`) then boots
/// Linux from RAM at once (no USB console to wait for), with `PRISME_BOOT=nand`. `"P1NB"`, and its
/// complement.
pub const UBOOT_HANDOVER: [u32; 2] = [0x424E_3150, !0x424E_3150];

/// The parts, in their order in the stream and in the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    UBoot = 1,
    Kernel = 2,
    Dtb = 3,
    Initrd = 4,
}

/// The parts' kinds, in order.
pub const KINDS: [Kind; 4] = [Kind::UBoot, Kind::Kernel, Kind::Dtb, Kind::Initrd];

impl Kind {
    /// Where the part goes.
    pub fn addr(self) -> u32 {
        match self {
            Kind::UBoot => UBOOT_ADDR,
            Kind::Kernel => KERNEL_ADDR,
            Kind::Dtb => DTB_ADDR,
            Kind::Initrd => INITRD_ADDR,
        }
    }
    /// Its largest size: up to the next part's address (the device tree: [`DTB_MAX`]).
    pub fn max(self) -> u32 {
        match self {
            Kind::Kernel => DTB_ADDR - KERNEL_ADDR,
            Kind::Dtb => DTB_MAX,
            Kind::UBoot => INITRD_ADDR - UBOOT_ADDR,
            Kind::Initrd => LOAD_END - INITRD_ADDR,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::UBoot => "U-Boot",
            Kind::Kernel => "kernel",
            Kind::Dtb => "device tree",
            Kind::Initrd => "root filesystem",
        }
    }
}

/// One part as the header describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub addr: u32,
    pub size: u32,
    /// Its first page in the stream.
    pub first: u32,
    pub pages: u32,
    /// U-Boot's entry (its IVT's); 0 for the others.
    pub entry: u32,
    pub sha256: [u8; 32],
}

/// The header: page 0 of the region's first two good blocks. Little-endian words:
///
/// | Bytes | Field |
/// |---|---|
/// | 0..4 | [`MAGIC`] |
/// | 4..8 | [`VERSION`] |
/// | 8..12 | [`HEADER_BYTES`] |
/// | 12..16, 16..20 | the region's first and last block |
/// | 20..24 | pages per block (64) |
/// | 24..28, 28..32 | the two header blocks |
/// | 32..64 | the skip map: bit `i` (byte `i / 8`, bit `i % 8`) = block `REGION_FIRST + i` skipped (bad) |
/// | 64..68 | parts (4) |
/// | 68..72 | pages of the stream |
/// | 72..76 | fence (0: none; reserved for marking the region's blocks bad later) |
/// | 76..80 | 0 |
/// | 80..336 | the four parts, 64 bytes each: kind, address, size, first page, pages, entry, 0, 0, SHA-256 |
/// | 336..400 | a label (ASCII, zero-padded: the kit's version) |
/// | 400..2016 | 0 |
/// | 2016..2048 | SHA-256 of bytes 0..2016 |
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub header_blocks: [u32; 2],
    pub skip: [u8; REGION_BLOCKS / 8],
    pub parts: [Part; 4],
    pub stream_pages: u32,
    pub fence: u32,
    pub label: [u8; 64],
}

/// Why the region could not be loaded (the breadcrumb's error: `0x80 |` [`OsError::code`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsError {
    /// No block of the first [`HEADER_SEARCH`] holds a valid header.
    NoHeader,
    /// The header's fields break a rule.
    Header,
    /// A page the controller did not deliver.
    Read(u32),
    /// A page that does not decode.
    Uncorrectable(u32),
    /// A page whose metadata is not ours, or not for its address.
    Signature(u32),
    /// A part's SHA-256 differs.
    Hash(Kind),
}

impl OsError {
    /// Its code (low byte of the breadcrumb's error word; the page in bits 8..31 for a page error).
    pub fn code(self) -> u32 {
        match self {
            OsError::NoHeader => 0x80,
            OsError::Header => 0x81,
            OsError::Read(p) => 0x82 | (p << 8),
            OsError::Uncorrectable(p) => 0x83 | (p << 8),
            OsError::Signature(p) => 0x84 | (p << 8),
            OsError::Hash(k) => 0x88 | k as u32,
        }
    }
}

fn le32(b: &[u8], at: usize) -> u32 {
    let w: [u8; 4] = b[at..at + 4].try_into().unwrap_or([0; 4]);
    u32::from_le_bytes(w)
}
fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The metadata bytes of a region page (`page`: its number in the chip).
pub fn meta(page: u32) -> [u8; META_BYTES] {
    let mut m = [0xFFu8; META_BYTES];
    m[0] = MARKER_GOOD;
    m[1..5].copy_from_slice(&META_SIG);
    m[5..9].copy_from_slice(&page.to_le_bytes());
    m
}

/// The metadata decoded from `page` is ours, for that page.
pub fn meta_ok(m: &[u8], page: u32) -> bool {
    m.len() >= META_BYTES && m[..META_BYTES] == meta(page)
}

/// `block` (a chip block) is in the region.
pub fn in_region(block: u32) -> bool {
    (REGION_FIRST..=REGION_LAST).contains(&block)
}

/// The region's good blocks in order: `blocks[..n]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Map {
    pub blocks: [u16; REGION_BLOCKS],
    pub n: usize,
}

impl Map {
    /// The blocks of the region not in `skip`.
    pub fn good(skip: &[u8; REGION_BLOCKS / 8]) -> Map {
        let mut m = Map { blocks: [0; REGION_BLOCKS], n: 0 };
        for i in 0..REGION_BLOCKS {
            if skip[i / 8] & (1 << (i % 8)) == 0 {
                m.blocks[m.n] = (REGION_FIRST as usize + i) as u16;
                m.n += 1;
            }
        }
        m
    }
    /// Stream page `s`: its chip page (the good blocks after the two header blocks), if inside.
    pub fn page(&self, s: u32) -> Option<u32> {
        let k = 2 + (s >> 6) as usize;
        (k < self.n).then(|| u32::from(self.blocks[k]) * PPB + (s & (PPB - 1)))
    }
    /// Pages the stream can hold.
    pub fn capacity(&self) -> u32 {
        self.n.saturating_sub(2) as u32 * PPB
    }
}

/// Pages for `size` bytes.
pub fn pages_of(size: u32) -> u32 {
    size.div_ceil(DATA as u32)
}

impl Header {
    /// Is region block `block` skipped?
    pub fn skipped(&self, block: u32) -> bool {
        in_region(block) && {
            let i = (block - REGION_FIRST) as usize;
            self.skip[i / 8] & (1 << (i % 8)) != 0
        }
    }

    /// The good blocks.
    pub fn map(&self) -> Map {
        Map::good(&self.skip)
    }

    /// The header page (its SHA-256 at the end).
    pub fn encode(&self) -> [u8; HEADER_BYTES] {
        let mut b = [0u8; HEADER_BYTES];
        put32(&mut b, 0, MAGIC);
        put32(&mut b, 4, VERSION);
        put32(&mut b, 8, HEADER_BYTES as u32);
        put32(&mut b, 12, REGION_FIRST);
        put32(&mut b, 16, REGION_LAST);
        put32(&mut b, 20, PPB);
        put32(&mut b, 24, self.header_blocks[0]);
        put32(&mut b, 28, self.header_blocks[1]);
        b[32..64].copy_from_slice(&self.skip);
        put32(&mut b, 64, 4);
        put32(&mut b, 68, self.stream_pages);
        put32(&mut b, 72, self.fence);
        for (i, p) in self.parts.iter().enumerate() {
            let at = 80 + 64 * i;
            put32(&mut b, at, p.kind as u32);
            put32(&mut b, at + 4, p.addr);
            put32(&mut b, at + 8, p.size);
            put32(&mut b, at + 12, p.first);
            put32(&mut b, at + 16, p.pages);
            put32(&mut b, at + 20, p.entry);
            b[at + 32..at + 64].copy_from_slice(&p.sha256);
        }
        b[336..400].copy_from_slice(&self.label);
        let h = sha256(&b[..HEADER_HASH_AT]);
        b[HEADER_HASH_AT..].copy_from_slice(&h);
        b
    }

    /// Reads a header page: its hash, then every rule ([`Header::check`]).
    pub fn decode(b: &[u8]) -> Result<Header, OsError> {
        if b.len() != HEADER_BYTES || le32(b, 0) != MAGIC {
            return Err(OsError::NoHeader);
        }
        if sha256(&b[..HEADER_HASH_AT])[..] != b[HEADER_HASH_AT..] {
            return Err(OsError::NoHeader);
        }
        let fixed = [(4, VERSION), (8, HEADER_BYTES as u32), (12, REGION_FIRST), (16, REGION_LAST), (20, PPB), (64, 4)];
        if fixed.iter().any(|(at, v)| le32(b, *at) != *v) || le32(b, 76) != 0 || b[400..HEADER_HASH_AT].iter().any(|x| *x != 0)
        {
            return Err(OsError::Header);
        }
        let mut skip = [0u8; REGION_BLOCKS / 8];
        skip.copy_from_slice(&b[32..64]);
        let mut parts = [Part { kind: Kind::UBoot, addr: 0, size: 0, first: 0, pages: 0, entry: 0, sha256: [0; 32] }; 4];
        for (i, p) in parts.iter_mut().enumerate() {
            let at = 80 + 64 * i;
            if le32(b, at) != KINDS[i] as u32 || le32(b, at + 24) != 0 || le32(b, at + 28) != 0 {
                return Err(OsError::Header);
            }
            p.kind = KINDS[i];
            p.addr = le32(b, at + 4);
            p.size = le32(b, at + 8);
            p.first = le32(b, at + 12);
            p.pages = le32(b, at + 16);
            p.entry = le32(b, at + 20);
            p.sha256.copy_from_slice(&b[at + 32..at + 64]);
        }
        let mut label = [0u8; 64];
        label.copy_from_slice(&b[336..400]);
        let h = Header {
            header_blocks: [le32(b, 24), le32(b, 28)],
            skip,
            parts,
            stream_pages: le32(b, 68),
            fence: le32(b, 72),
            label,
        };
        h.check()?;
        Ok(h)
    }

    /// The rules: the header blocks are the region's first two good blocks; the parts in order, at
    /// their addresses, within their sizes, one after another in the stream from page 0, which fits
    /// the good blocks; U-Boot's entry inside U-Boot; no fence (version 1).
    pub fn check(&self) -> Result<(), OsError> {
        let m = self.map();
        if m.n < 3 || self.header_blocks != [u32::from(m.blocks[0]), u32::from(m.blocks[1])] || self.fence != 0 {
            return Err(OsError::Header);
        }
        let mut next = 0u32;
        for (p, kind) in self.parts.iter().zip(KINDS) {
            let entry_ok = match kind {
                Kind::UBoot => p.entry >= p.addr && p.entry < p.addr.saturating_add(p.size),
                _ => p.entry == 0,
            };
            if p.kind != kind
                || p.addr != kind.addr()
                || p.size == 0
                || p.size > kind.max()
                || p.pages != pages_of(p.size)
                || p.first != next
                || !entry_ok
            {
                return Err(OsError::Header);
            }
            next = p.first + p.pages;
        }
        if self.stream_pages != next || next > m.capacity() {
            return Err(OsError::Header);
        }
        Ok(())
    }

    /// U-Boot's entry.
    pub fn entry(&self) -> u32 {
        self.parts[0].entry
    }

    /// Pages to read in all.
    pub fn total_pages(&self) -> u32 {
        self.stream_pages
    }
}

/// Reads and decodes `page` (a region page), its metadata checked.
fn read_ours<N: Nand>(r: &mut Reader, nand: &mut N, page: u32) -> Result<(), OsError> {
    match r.read(nand, page) {
        Ok(Status::Clean | Status::Corrected(_)) => {}
        // Every page of a part is programmed (its parity is not all ones even for 0xFF data): an
        // erased page is not ours.
        Ok(Status::Erased) => return Err(OsError::Signature(page)),
        Ok(Status::Uncorrectable) => return Err(OsError::Uncorrectable(page)),
        Err(crate::boot::BootError::Read(_)) => return Err(OsError::Read(page)),
        Err(_) => return Err(OsError::Uncorrectable(page)),
    }
    if !meta_ok(&r.meta, page) {
        return Err(OsError::Signature(page));
    }
    Ok(())
}

/// The header: page 0 of the first of the region's first [`HEADER_SEARCH`] blocks that holds a
/// valid one naming that block as one of its two header blocks.
pub fn find_header<N: Nand>(r: &mut Reader, nand: &mut N) -> Result<Header, OsError> {
    let mut why = OsError::NoHeader;
    for b in REGION_FIRST..REGION_FIRST + HEADER_SEARCH {
        let page = b * PPB;
        match read_ours(r, nand, page) {
            Ok(()) => {}
            Err(e) => {
                if matches!(why, OsError::NoHeader) && !matches!(e, OsError::Signature(_)) {
                    why = e;
                }
                continue;
            }
        }
        match Header::decode(&r.payload) {
            Ok(h) if h.header_blocks.contains(&b) => return Ok(h),
            Ok(_) => why = OsError::Header,
            Err(e) => {
                if e == OsError::Header {
                    why = e;
                }
            }
        }
    }
    Err(why)
}

/// Progress while loading (the menu draws a bar).
pub trait Progress {
    /// `done` of `total` pages read.
    fn step(&mut self, done: u32, total: u32);
}

impl Progress for () {
    fn step(&mut self, _: u32, _: u32) {}
}

/// Loads every part of `h` into memory (each page decoded, its metadata checked, its payload
/// copied to the part's address) and checks each part's SHA-256. Returns U-Boot's entry. Nothing
/// is jumped to here: the caller does, only on `Ok`.
pub fn load<N: Nand>(
    h: &Header,
    r: &mut Reader,
    nand: &mut N,
    mem: &mut dyn Memory,
    progress: &mut dyn Progress,
) -> Result<u32, OsError> {
    h.check()?;
    let map = h.map();
    let total = h.total_pages();
    let mut done = 0;
    for p in &h.parts {
        let mut sha = Sha256::new();
        let mut left = p.size as usize;
        let mut addr = p.addr;
        for k in 0..p.pages {
            let page = map.page(p.first + k).ok_or(OsError::Header)?;
            read_ours(r, nand, page)?;
            let n = left.min(DATA);
            sha.update(&r.payload[..n]);
            mem.copy_to(addr, &r.payload[..n]);
            left -= n;
            addr = addr.wrapping_add(n as u32);
            done += 1;
            progress.step(done, total);
        }
        if sha.finish() != p.sha256 {
            return Err(OsError::Hash(p.kind));
        }
    }
    Ok(h.entry())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::boot::tests::{geo, Chip};
    use crate::config::tests::g2;
    use prisme_g2_layout::geometry::encode_page;

    /// A raw region page holding `payload` with our metadata.
    pub fn enc(page: u32, payload: &[u8]) -> Vec<u8> {
        let g = geo();
        let mut p = payload.to_vec();
        p.resize(DATA, 0xFF);
        encode_page(&g, &g.codes().unwrap(), &meta(page), &p, crate::page::RAW)
    }

    fn part(kind: Kind, size: u32, first: u32, data: &[u8]) -> Part {
        Part {
            kind,
            addr: kind.addr(),
            size,
            first,
            pages: pages_of(size),
            entry: if kind == Kind::UBoot { UBOOT_ADDR + 0x1000 } else { 0 },
            sha256: sha256(data),
        }
    }

    pub struct Os {
        pub header: Header,
        pub parts: Vec<Vec<u8>>,
    }

    /// A small OS image (four parts of a few pages) on `chip`, skipping `bad` region blocks.
    pub fn put_os(chip: &mut Chip, bad: &[u32]) -> Os {
        let sizes = [5000u32, 9000, 700, 140_000];
        let data: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, s)| (0..*s).map(|j| (j as u8).wrapping_mul(7).wrapping_add(i as u8 * 31) ^ (j >> 9) as u8).collect())
            .collect();
        let mut skip = [0u8; REGION_BLOCKS / 8];
        for b in bad {
            let i = (b - REGION_FIRST) as usize;
            skip[i / 8] |= 1 << (i % 8);
        }
        let map = Map::good(&skip);
        let mut first = 0;
        let mut parts = [part(Kind::UBoot, 1, 0, &[]); 4];
        for (i, k) in KINDS.iter().enumerate() {
            parts[i] = part(*k, sizes[i], first, &data[i]);
            first += parts[i].pages;
        }
        let mut label = [0u8; 64];
        label[..4].copy_from_slice(b"test");
        let header = Header {
            header_blocks: [u32::from(map.blocks[0]), u32::from(map.blocks[1])],
            skip,
            parts,
            stream_pages: first,
            fence: 0,
            label,
        };
        let hp = header.encode();
        for b in header.header_blocks {
            chip.pages.insert(b * PPB, enc(b * PPB, &hp));
        }
        for (p, d) in header.parts.iter().zip(&data) {
            for (k, c) in d.chunks(DATA).enumerate() {
                let page = map.page(p.first + k as u32).unwrap();
                chip.pages.insert(page, enc(page, c));
            }
        }
        Os { header, parts: data }
    }

    /// DRAM as a map of written ranges.
    #[derive(Default)]
    pub struct Dram(pub std::collections::BTreeMap<u32, Vec<u8>>);
    impl Memory for Dram {
        fn copy_to(&mut self, addr: u32, data: &[u8]) {
            self.0.insert(addr, data.to_vec());
        }
    }
    impl Dram {
        pub fn at(&self, addr: u32, len: usize) -> Vec<u8> {
            let mut out = Vec::new();
            let mut a = addr;
            while out.len() < len {
                let d = self.0.get(&a).expect("written");
                out.extend_from_slice(d);
                a += d.len() as u32;
            }
            out.truncate(len);
            out
        }
    }

    fn reader() -> Reader {
        Reader::new(&g2()).unwrap()
    }

    #[test]
    fn header_round_trip_and_rules() {
        let mut chip = Chip::default();
        let os = put_os(&mut chip, &[3840, 3843]);
        let h = os.header.clone();
        assert_eq!(h.header_blocks, [3841, 3842]);
        assert_eq!(Header::decode(&h.encode()), Ok(h.clone()));
        // A bit anywhere: the header's hash refuses it.
        for at in [0usize, 40, 100, 300, 1000, 2047] {
            let mut b = h.encode();
            b[at] ^= 4;
            assert!(Header::decode(&b).is_err(), "byte {at}");
        }
        // Each rule, with the hash recomputed.
        let bad = |f: &dyn Fn(&mut Header)| {
            let mut x = h.clone();
            f(&mut x);
            assert_eq!(Header::decode(&x.encode()), Err(OsError::Header));
        };
        bad(&|x| x.header_blocks = [3840, 3841]);
        bad(&|x| x.header_blocks = [3842, 3841]);
        bad(&|x| x.fence = 1);
        bad(&|x| x.parts[1].addr += 4);
        bad(&|x| x.parts[2].size = DTB_MAX + 1);
        bad(&|x| x.parts[3].first += 1);
        bad(&|x| x.parts[0].entry = KERNEL_ADDR);
        bad(&|x| x.parts[2].entry = 1);
        bad(&|x| x.parts[1].pages += 1);
        bad(&|x| x.stream_pages += 1);
        bad(&|x| x.parts.swap(1, 2));
        bad(&|x| x.parts[3].size = LOAD_END - INITRD_ADDR + 1);
        // More pages than the good blocks hold.
        bad(&|x| {
            x.skip = [0xFF; 32];
            x.skip[0] = 0b1111_1000;
        });
        // A part that does not fit in the region.
        let mut x = h.clone();
        x.parts[3].size = 260 * 64 * 2048;
        x.parts[3].pages = pages_of(x.parts[3].size);
        x.stream_pages = x.parts[3].first + x.parts[3].pages;
        assert!(x.check().is_err());
    }

    #[test]
    fn the_map_skips_bad_blocks_and_the_header_blocks() {
        let mut skip = [0u8; 32];
        skip[0] = 0b0000_0101; // 3840, 3842
        skip[31] = 0x80; // 4095
        let m = Map::good(&skip);
        assert_eq!(m.n, 253);
        assert_eq!(&m.blocks[..3], &[3841, 3843, 3844]);
        assert_eq!(m.page(0), Some(3844 * 64));
        assert_eq!(m.page(65), Some(3845 * 64 + 1));
        assert_eq!(m.capacity(), 251 * 64);
        assert_eq!(m.page(251 * 64 - 1), Some(4094 * 64 + 63));
        assert_eq!(m.page(251 * 64), None);
    }

    #[test]
    fn loads_every_part_across_bad_blocks_bit_for_bit() {
        for bad in [&[][..], &[3840, 3842, 3846][..], &[3841, 3844, 3845, 3850][..]] {
            let mut chip = Chip::default();
            let os = put_os(&mut chip, bad);
            let mut r = reader();
            let h = find_header(&mut r, &mut chip).unwrap();
            assert_eq!(h, os.header);
            // (The header search reads page 0 of the first blocks, bad or not: a read only.)
            assert!(chip.reads.iter().all(|p| p % 64 == 0 && in_region(p / 64)));
            chip.reads.clear();
            let mut mem = Dram::default();
            struct Count(u32, u32);
            impl Progress for Count {
                fn step(&mut self, d: u32, t: u32) {
                    assert_eq!(d, self.0 + 1);
                    self.0 = d;
                    self.1 = t;
                }
            }
            let mut c = Count(0, 0);
            assert_eq!(load(&h, &mut r, &mut chip, &mut mem, &mut c), Ok(UBOOT_ADDR + 0x1000));
            assert_eq!((c.0, c.1), (h.stream_pages, h.stream_pages));
            for (p, d) in h.parts.iter().zip(&os.parts) {
                assert_eq!(&mem.at(p.addr, d.len()), d, "{bad:?} {:?}", p.kind);
            }
            // Loading never reads a bad block, nor anything outside the region.
            for page in &chip.reads {
                let b = page / 64;
                assert!(in_region(b) && !bad.contains(&b), "read page {page}");
            }
        }
    }

    #[test]
    fn bit_errors_are_corrected_and_every_fault_refused() {
        let mut chip = Chip::default();
        let os = put_os(&mut chip, &[3845]);
        let h = os.header.clone();
        let map = h.map();
        // Up to 4 bit errors per ECC block: corrected.
        let p = map.page(3).unwrap();
        for at in [5usize, 700, 1300, 2000] {
            chip.pages.get_mut(&p).unwrap()[at] ^= 0x01;
        }
        let mut r = reader();
        let mut mem = Dram::default();
        assert!(load(&h, &mut r, &mut chip, &mut mem, &mut ()).is_ok());
        // Too many: refused, never jumped to.
        let mut c2 = Chip { pages: chip.pages.clone(), ..Default::default() };
        let q = map.page(10).unwrap();
        for at in [600usize, 610, 620, 630, 640] {
            c2.pages.get_mut(&q).unwrap()[at] ^= 0x01;
        }
        assert_eq!(load(&h, &mut r, &mut c2, &mut Dram::default(), &mut ()), Err(OsError::Uncorrectable(q)));
        // A page moved (the right bytes at the wrong address): its metadata says so.
        let mut c3 = Chip { pages: chip.pages.clone(), ..Default::default() };
        let a = map.page(4).unwrap();
        let b = map.page(5).unwrap();
        let pa = c3.pages[&a].clone();
        c3.pages.insert(b, pa);
        assert_eq!(load(&h, &mut r, &mut c3, &mut Dram::default(), &mut ()), Err(OsError::Signature(b)));
        // A page of a part erased.
        let mut c4 = Chip { pages: chip.pages.clone(), ..Default::default() };
        c4.pages.remove(&map.page(20).unwrap());
        assert!(matches!(load(&h, &mut r, &mut c4, &mut Dram::default(), &mut ()), Err(OsError::Signature(_))));
        // A part's bytes changed but re-encoded (valid ECC and metadata): its SHA-256 refuses it.
        let mut c5 = Chip { pages: chip.pages.clone(), ..Default::default() };
        let k = map.page(h.parts[1].first).unwrap();
        let mut d = os.parts[1][..DATA].to_vec();
        d[100] ^= 1;
        c5.pages.insert(k, enc(k, &d));
        assert_eq!(load(&h, &mut r, &mut c5, &mut Dram::default(), &mut ()), Err(OsError::Hash(Kind::Kernel)));
        // A controller that delivers nothing.
        let mut dead = Chip { pages: chip.pages.clone(), dead: true, ..Default::default() };
        assert!(matches!(find_header(&mut r, &mut dead), Err(OsError::Read(_))));
    }

    #[test]
    fn the_header_is_found_from_its_second_copy_and_a_missing_one_is_said() {
        let mut chip = Chip::default();
        let os = put_os(&mut chip, &[]);
        let mut r = reader();
        // The first copy damaged beyond correction: the second.
        let p = 3840 * 64;
        for at in [600usize, 610, 620, 630, 640] {
            chip.pages.get_mut(&p).unwrap()[at] ^= 0x01;
        }
        assert_eq!(find_header(&mut r, &mut chip), Ok(os.header.clone()));
        // A header copy found in a block it does not name: refused.
        let mut c = Chip::default();
        c.pages.insert(3845 * 64, enc(3845 * 64, &os.header.encode()));
        assert_eq!(find_header(&mut r, &mut c), Err(OsError::Header));
        // An empty region.
        assert_eq!(find_header(&mut r, &mut Chip::default()), Err(OsError::NoHeader));
        // Someone else's page (another metadata) at page 0: not ours.
        let g = geo();
        let mut c = Chip::default();
        c.pages.insert(3840 * 64, encode_page(&g, &g.codes().unwrap(), &[0xFF; 36], &os.header.encode(), crate::page::RAW));
        assert_eq!(find_header(&mut r, &mut c), Err(OsError::NoHeader));
        // Only the region's first HEADER_SEARCH blocks are looked at.
        assert!(chip.reads.iter().all(|p| *p >= 3840 * 64));
    }

    #[test]
    fn meta_puts_the_marker_on_raw_byte_2048_and_names_the_page() {
        let m = meta(3900 * 64 + 5);
        assert_eq!(m[0], MARKER_GOOD);
        assert_eq!(&m[1..5], b"P1OS");
        assert!(meta_ok(&m, 3900 * 64 + 5) && !meta_ok(&m, 3900 * 64 + 6));
        let raw = enc(3900 * 64 + 5, &[0u8; DATA]);
        assert_eq!(raw[DATA], 0xFF, "raw byte 2048 (the factory marker's position) is metadata byte 0");
    }

    #[test]
    fn error_codes() {
        assert_eq!(OsError::NoHeader.code(), 0x80);
        assert_eq!(OsError::Read(5).code(), 0x582);
        assert_eq!(OsError::Hash(Kind::Initrd).code(), 0x8c);
    }
}
