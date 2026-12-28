//! TEST ONLY (feature `qemu-test`), never installed: the loader's hardware replaced for QEMU's
//! mcimx6ul-evk, which models neither the GPMI nor the KPP.
//!
//! - the NAND: raw pages (2112 bytes each, page 0 first) in DRAM at [`NAND_BASE`], loaded by the
//!   test (`tools/g2/install/tests/qemu-loader-test.sh`);
//! - the keys: a mailbox in DRAM at [`MAILBOX`]: `"KEYS"`, the matrix (8 bytes), the number of
//!   scans it stays down (0 = forever), flags (bit 0: as if the ROM's secondary boot had come
//!   back; bit 1: an undefined instruction, to test the exception path; bit 2: the NAND does not
//!   answer; bit 3: `SRC_GPR9` holds the menu's "HP once" marker, as after the menu's reset (QEMU's
//!   own reset clears GPR9, so the test build writes it at start)), the chip's pages; then the boot menu's key script (phase 4b): a count, then one
//!   word per key (column in bits 0..7, row in bits 8..15), each up for 3 scans then down for 3,
//!   after the first matrix's `stays` scans; all keys up after the script;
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

pub fn trap_test() {
    if mb(0) == u32::from_le_bytes(*b"KEYS") && mb(4) & 2 != 0 {
        log("P1LD: test: undefined instruction\n");
        // SAFETY: deliberately raises the undefined-instruction exception (test of the vectors).
        unsafe { core::arch::asm!("udf #0") };
    }
}

static SCANS: AtomicU32 = AtomicU32::new(0);

pub fn keys() -> Matrix {
    if mb(0) != u32::from_le_bytes(*b"KEYS") {
        return [0; 8];
    }
    let n = SCANS.load(Ordering::Relaxed);
    SCANS.store(n + 1, Ordering::Relaxed);
    let stays = mb(3);
    if stays != 0 && n >= stays {
        // The menu's script: step k is up for scans 6k..6k+2, down for 6k+3..6k+5.
        let k = (n - stays) / 6;
        if k < mb(6).min(32) && (n - stays) % 6 >= 3 {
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
    dead: bool,
}

impl Nand for RamNand {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        if self.dead {
            return false;
        }
        if page >= self.pages {
            raw.fill(0xff);
            return true;
        }
        let at = NAND_BASE + page as usize * RAW;
        for (i, b) in raw.iter_mut().enumerate() {
            // SAFETY: the test's NAND image in DRAM.
            *b = unsafe { read_volatile((at + i) as *const u8) };
        }
        true
    }
}

pub fn nand() -> Option<RamNand> {
    let ok = mb(0) == u32::from_le_bytes(*b"KEYS");
    Some(RamNand { pages: if ok { mb(5) } else { 0 }, dead: ok && mb(4) & 4 != 0 })
}

pub fn end(_: &mut RamNand) {}

pub fn other_packing(_: &mut RamNand) -> bool {
    false
}
