//! TEST ONLY (feature `qemu-test`), never installed: the loader's hardware replaced for QEMU's
//! mcimx6ul-evk, which models neither the GPMI nor the KPP.
//!
//! - the NAND: raw pages (2112 bytes each, page 0 first) in DRAM at [`NAND_BASE`], loaded by the
//!   test (`tools/g2/install/tests/qemu-loader-test.sh`);
//! - the keys: a mailbox in DRAM at [`MAILBOX`]: `"KEYS"`, the matrix (8 bytes), the number of
//!   scans it stays down (0 = forever), flags (bit 0: as if the ROM's secondary boot had come
//!   back; bit 1: an undefined instruction, to test the exception path; bit 2: the NAND does not
//!   answer (the controller busy); bits 4, 5: the chip never ready, no data (the GPMI's faults,
//!   `boot::outcome`); bit 6: wrong bytes delivered (every byte XOR 0x5A); bit 7: every page
//!   reads all ones; bit 3: `SRC_GPR9` holds the menu's "HP once" marker, as after the menu's reset (QEMU's
//!   own reset clears GPR9, so the test build writes it at start); bit 9: the first page read never returns
//!   (a stall as #97's on the calculator: the trail marks APBH_CTRL1 and 1056 bytes come, then the CPU
//!   never returns), the chip's pages; then the boot menu's key script (phase 4b): a count, then one
//!   word per key (column in bits 0..7, row in bits 8..15), each up for 3 scans then down for 3,
//!   after the first matrix's `stays` scans; all keys up after the script;
//! - the NAND region of Pr1sme (install-design §10, blocks 3840..4095): when mailbox word 40 is
//!   `"REGN"`, region page `k` (chip page `3840·64 + k`) is at [`REGION_BASE`] + 2112·k for the
//!   word 41 pages given (above the G2's 256 MiB: QEMU's board has 512 MiB), erased beyond;
//! - progress lines on UART1.
//!
//! The SRC, the watchdog, the DCD and the copy are the real code (QEMU models the SRC and the
//! watchdog; with `-no-reboot` the watchdog's reset ends QEMU).

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, Ordering};

use prisme_g2_loader::boot::Nand;
use prisme_g2_loader::keys::Matrix;
use prisme_g2_loader::page::RAW;

/// Marks a test build: `tools/g2/install` refuses to make install images of one.
#[no_mangle]
#[used]
pub static P1LD_QEMU_TEST: [u8; 16] = *b"P1LD-QEMU-TEST!!";

pub const NAND_BASE: usize = 0x8800_0000;
/// The region's pages in the test (above the G2's DRAM, so nothing loaded can overwrite them).
pub const REGION_BASE: usize = 0x9000_0000;
pub const MAILBOX: usize = 0x87F0_0000;
const UART1: usize = 0x0202_0000;

fn mb(w: usize) -> u32 {
    // SAFETY: the test's mailbox in DRAM.
    unsafe { read_volatile((MAILBOX + 4 * w) as *const u32) }
}

pub fn log(s: &str) {
    // SAFETY: QEMU's UART1 (enable, transmit); test builds only.
    unsafe {
        write_volatile((UART1 + 0x80) as *mut u32, 1);
        write_volatile((UART1 + 0x84) as *mut u32, (1 << 14) | (1 << 2) | (1 << 1));
        for b in s.bytes() {
            write_volatile((UART1 + 0x40) as *mut u32, u32::from(b));
        }
    }
}

pub fn secondary_preset() -> bool {
    mb(0) == u32::from_le_bytes(*b"KEYS") && mb(4) & 1 != 0
}

pub fn hp_once_preset() {
    if mb(0) == u32::from_le_bytes(*b"KEYS") && mb(4) & 8 != 0 {
        // SAFETY: QEMU's SRC_GPR9; test builds only (stands for the marker the menu wrote before
        // its reset).
        unsafe {
            write_volatile(prisme_g2_loader::regs::SRC_GPR9 as usize as *mut u32, prisme_g2_loader::regs::HP_ONCE)
        };
    }
}

/// QEMU models no MMDC: mailbox flag 0x400 stands for "the DRAM controller is set up" (a warm reset
/// after Linux).
pub fn mmdc_live() -> bool {
    mb(0) == u32::from_le_bytes(*b"KEYS") && mb(4) & 0x400 != 0
}

pub fn trap_test() {
    if mb(0) == u32::from_le_bytes(*b"KEYS") && mb(4) & 2 != 0 {
        log("P1LD: test: undefined instruction\n");
        // SAFETY: deliberately raises the undefined-instruction exception (test of the vectors).
        unsafe { core::arch::asm!("udf #0") };
    }
}

static SCANS: AtomicU32 = AtomicU32::new(0);

pub fn keys() -> (Matrix, u32) {
    (keys_matrix(), 1 << 12)
}

fn keys_matrix() -> Matrix {
    if mb(0) != u32::from_le_bytes(*b"KEYS") {
        return [0; 8];
    }
    let n = SCANS.load(Ordering::Relaxed);
    SCANS.store(n + 1, Ordering::Relaxed);
    let stays = mb(3);
    if stays != 0 && n >= stays {
        // The menu's script: step k is up for scans 6k..6k+2, down for 6k+3..6k+5.
        // (n - stays) / 6 and % 6 without a division routine (the image's budget): the
        // multiply-shift is exact for x < 2^16 (the scans are far fewer).
        let x = (n - stays).min(0xffff);
        let k = (x * 43_691) >> 18;
        let r = x - 6 * k;
        if k < mb(6).min(32) && r >= 3 {
            let key = mb(7 + k as usize);
            let mut m = [0u8; 8];
            m[(key & 7) as usize] = 1 << ((key >> 8) & 7);
            return m;
        }
        return [0; 8];
    }
    let a = mb(1).to_le_bytes();
    let b = mb(2).to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]]
}

pub struct RamNand {
    pages: u32,
    region_pages: u32,
    flags: u32,
    fault: u32,
}

impl Nand for RamNand {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        use prisme_g2_loader::boot::outcome;
        use prisme_g2_loader::trail;
        crate::hw::mark(trail::PAGE_TAG | page);
        if self.flags & 0x200 != 0 {
            crate::hw::trail_w(trail::PROGRESS, 1056);
            crate::hw::mark(prisme_g2_loader::regs::APBH_CTRL1);
            loop {
                core::hint::spin_loop();
            }
        }
        self.fault = [(4, outcome::BUSY), (16, outcome::NOT_READY), (32, outcome::NO_DATA)]
            .iter()
            .find(|(bit, _)| self.flags & bit != 0)
            .map_or(0, |(_, o)| *o);
        if self.fault != 0 {
            return false;
        }
        let region = prisme_g2_loader::osimage::REGION_FIRST * prisme_g2_loader::osimage::PPB;
        let at = if page >= region && self.region_pages != 0 {
            if page - region >= self.region_pages {
                raw.fill(0xff);
                return true;
            }
            REGION_BASE + (page - region) as usize * RAW
        } else {
            if page >= self.pages || self.flags & 0x80 != 0 {
                raw.fill(0xff);
                return true;
            }
            NAND_BASE + page as usize * RAW
        };
        let x = if self.flags & 0x40 != 0 { 0x5a } else { 0 };
        for (i, b) in raw.iter_mut().enumerate() {
            // SAFETY: the test's NAND image in DRAM.
            *b = unsafe { read_volatile((at + i) as *const u8) } ^ x;
        }
        true
    }

    fn fault(&self) -> u32 {
        self.fault
    }
}

pub fn nand() -> Result<RamNand, u32> {
    let ok = mb(0) == u32::from_le_bytes(*b"KEYS");
    let region = ok && mb(40) == u32::from_le_bytes(*b"REGN");
    Ok(RamNand {
        pages: if ok { mb(5) } else { 0 },
        region_pages: if region { mb(41) } else { 0 },
        flags: if ok { mb(4) } else { 0 },
        fault: 0,
    })
}

/// The "GPMI_STAT" of the stand-in: its last fault.
pub fn stat(n: &RamNand) -> u32 {
    n.fault
}

/// The stand-in's "bytes got before the controller stopped": 4 (one word), so that the QEMU test
/// sees the RAM-test evidence's field.
pub fn got(_: &RamNand, o: u32) -> u32 {
    if o == prisme_g2_loader::boot::outcome::NO_DATA {
        4
    } else {
        0
    }
}

/// The stand-in's GPMI_DEBUG2/3: fixed markers.
pub fn debug(_: &RamNand) -> (u32, u32) {
    (0xD2D2_D2D2, 0xD3D3_D3D3)
}

/// The stand-in's GPMI evidence (never called: the QEMU test build records the codes only, as the
/// production build; the RAM-test build's evidence is `hw::gpmi_evidence`).
pub fn evidence(stat: u32) {
    crate::hw::crumb(crate::hw::crumb::GPR10_AT_ENTRY, 0x7E57_0000 | stat);
}

pub fn end(_: &mut RamNand) {}
