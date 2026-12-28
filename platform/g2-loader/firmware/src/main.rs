//! Pr1sme's NAND chain-loader for the HP Prime G2 (phase 4a): the program the boot ROM starts.
//!
//! ```text
//! ROM ──> _start (SVC, IRQ/FIQ masked, own stack, .bss zeroed, own exception vectors)
//!         │ SRC_GPR10 bit 30 set? (the ROM's secondary boot came back here) -> remember, clear it
//!         │ "HP once" in SRC_GPR9 (the menu chose HP before this reset)? -> clear it, HP ─────┐
//!         │ keys (KPP, debounced; KPP, pads and clock put back)                              │
//!         ├─ 2 alone ────────────────────────────────────> USB loading mode (GPR9/GPR10, warm reset)
//!         ├─ 3 alone, or no key and the --menu-on-reset rule says RESET (off by default) ─> the
//!         │    boot menu (phase 4b): Pr1sme's DCD, the display; HP OS ("HP once", cold reset),
//!         │    Pr1sme / USB loading mode (as 2), Power off (SNVS_LPCR DP_EN|TOP)            │
//!         ├─ 1 alone: wait until it is up (at most ~10 s) ─┐
//!         └─ nothing / anything else ──────────────────────┤ <────────────────────────────┘
//!                                                          v
//!            HP: the configuration block (from HP's FCB, written by the installer) checked;
//!            [config: ROM start] -> the ROM's secondary boot
//!            GPMI reads proven: the loader's own first page read back from NAND
//!            DBBT; HP's firmware 1, else 2: headers, DCD, copy, jump in the ROM's CPU state
//!            nothing worked -> the ROM's secondary boot, or (if that already came back here)
//!            USB loading mode: never a hang, never HP half-started
//! ```
//!
//! Any CPU exception lands in the same fallback. The loader writes no NAND, fuse or PMIC
//! register, and of the SNVS only `SNVS_LPCR` DP_EN|TOP for the menu's "Power off"
//! ([`prisme_g2_loader::regs`]). The 4a paths (no key, 1, 2, other keys) are unchanged by 4b.

#![no_std]
#![no_main]

// The test build replaces the KPP and GPMI with QEMU stand-ins: their code is still compiled.
#[cfg_attr(feature = "qemu-test", allow(dead_code))]
mod hw;
#[cfg(feature = "qemu-test")]
mod qemu;

use core::arch::global_asm;
use core::sync::atomic::{AtomicU32, Ordering};

use prisme_g2_loader::boot::{self, Reader};
use prisme_g2_loader::config::{self, Config, HpStart};
use prisme_g2_loader::keys::{self, Choice, KEY_1};
use prisme_g2_loader::menu::{self, Entry, Event, Menu};
use prisme_g2_loader::page::DATA;

global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "    cpsid if",
    "    mrs   r0, cpsr",
    "    bic   r0, r0, #0x1f",
    "    orr   r0, r0, #0x13", // SVC
    "    msr   cpsr_c, r0",
    "    ldr   sp, =__stack_top",
    "    ldr   r0, =__bss_start",
    "    ldr   r1, =__bss_end",
    "    mov   r2, #0",
    "1:  cmp   r0, r1",
    "    strlo r2, [r0], #4",
    "    blo   1b",
    "    bl    loader_main",
    "2:  b     2b",
    "",
    ".section .text.p1ld_vectors",
    ".balign 32",
    ".global p1ld_vectors",
    "p1ld_vectors:",
    "    b p1ld_exc", // reset
    "    b p1ld_exc", // undefined instruction
    "    b p1ld_exc", // SVC
    "    b p1ld_exc", // prefetch abort
    "    b p1ld_exc", // data abort
    "    b p1ld_exc", // (unused)
    "    b p1ld_exc", // IRQ
    "    b p1ld_exc", // FIQ
    "p1ld_exc:",
    "    cpsid if",
    "    mrs   r0, cpsr",
    "    bic   r0, r0, #0x1f",
    "    orr   r0, r0, #0x13",
    "    msr   cpsr_c, r0",
    "    ldr   sp, =__stack_top",
    "    bl    loader_exception",
    "3:  b     3b",
    "",
    // p1ld_jump(entry): HP's entry in the ROM's state: IRQ/FIQ masked, SVC, MMU and data cache
    // as the ROM left them (off; the loader never turns them on), instruction cache and branch
    // predictor invalidated (HP's code was just written to DRAM), r0-r3 zero.
    ".section .text.p1ld_jump",
    ".global p1ld_jump",
    "p1ld_jump:",
    "    mov   r4, r0",
    "    cpsid if",
    "    mov   r0, #0",
    "    dsb",
    "    mcr   p15, 0, r0, c7, c5, 0", // ICIALLU
    "    mcr   p15, 0, r0, c7, c5, 6", // BPIALL
    "    dsb",
    "    isb",
    "    mov   r1, #0",
    "    mov   r2, #0",
    "    mov   r3, #0",
    "    bx    r4",
);

extern "C" {
    static p1ld_vectors: u8;
    fn p1ld_jump(entry: u32) -> !;
}

/// The loader's image in the on-chip RAM (link.x).
const IMAGE_BASE: usize = 0x0090_7000;

/// Breadcrumb steps.
mod step {
    pub const START: u32 = 1;
    pub const KEYS: u32 = 2;
    pub const USB: u32 = 3;
    pub const CONFIG: u32 = 4;
    pub const SELF_TEST: u32 = 5;
    pub const DBBT: u32 = 6;
    pub const FW1: u32 = 7;
    pub const FW2: u32 = 8;
    pub const JUMP: u32 = 9;
    pub const SECONDARY: u32 = 10;
    pub const EXCEPTION: u32 = 11;
    pub const MENU: u32 = 12;
    pub const HP_ONCE: u32 = 13;
    pub const POWER_OFF: u32 = 14;
}

/// Whether the ROM's secondary boot already came back to the loader (see [`fallback`]).
static SECONDARY_TRIED: AtomicU32 = AtomicU32::new(0);
/// SCTLR and VBAR as the ROM left them (put back before HP's entry).
static ROM_SCTLR: AtomicU32 = AtomicU32::new(0);
static ROM_VBAR: AtomicU32 = AtomicU32::new(0);

fn sctlr() -> u32 {
    let v: u32;
    // SAFETY: reads the system control register.
    unsafe { core::arch::asm!("mrc p15, 0, {}, c1, c0, 0", out(reg) v, options(nomem, nostack)) };
    v
}
fn set_sctlr(v: u32) {
    // SAFETY: writes SCTLR: only V (bit 13, vectors at VBAR) and I (bit 12, instruction cache)
    // ever differ from the ROM's value, which is put back before HP's entry.
    unsafe { core::arch::asm!("mcr p15, 0, {}, c1, c0, 0", "isb", in(reg) v, options(nostack)) };
}
fn vbar() -> u32 {
    let v: u32;
    // SAFETY: reads VBAR.
    unsafe { core::arch::asm!("mrc p15, 0, {}, c12, c0, 0", out(reg) v, options(nomem, nostack)) };
    v
}
fn set_vbar(v: u32) {
    // SAFETY: points the exception vectors at the loader's (or back at the ROM's).
    unsafe { core::arch::asm!("mcr p15, 0, {}, c12, c0, 0", "isb", in(reg) v, options(nostack)) };
}

/// Puts the CPU state the loader changed back as the ROM left it.
fn rom_cpu_state() {
    set_vbar(ROM_VBAR.load(Ordering::Relaxed));
    set_sctlr(ROM_SCTLR.load(Ordering::Relaxed));
}

/// Nothing of HP's could be started by the loader: the ROM's secondary boot (Firmware 2 of the
/// new FCB, HP's firmware 1) unless it already came back here; then the USB loading mode, so
/// that the computer can uninstall without opening the case.
fn fallback() -> ! {
    rom_cpu_state();
    if SECONDARY_TRIED.load(Ordering::Relaxed) == 0 {
        hw::crumb(hw::crumb::STEP, step::SECONDARY);
        platform::log("P1LD: secondary boot (the ROM boots HP's firmware 1)\n");
        hw::secondary_boot()
    }
    hw::crumb(hw::crumb::STEP, step::USB);
    platform::log("P1LD: USB loading mode (the ROM's secondary boot came back)\n");
    hw::usb_mode()
}

#[no_mangle]
extern "C" fn loader_exception() -> ! {
    hw::crumb(hw::crumb::ERROR, 0xE0);
    hw::crumb(hw::crumb::STEP, step::EXCEPTION);
    platform::log("P1LD: CPU exception\n");
    fallback()
}

#[no_mangle]
extern "C" fn loader_main() -> ! {
    ROM_SCTLR.store(sctlr(), Ordering::Relaxed);
    ROM_VBAR.store(vbar(), Ordering::Relaxed);
    // SAFETY: the address of the vector table (32-byte aligned, link.x / .balign).
    set_vbar(unsafe { &p1ld_vectors as *const u8 as u32 });
    // V = 0: vectors at VBAR; I = 1: the instruction cache on (no MMU needed; invalidated first,
    // and SCTLR is put back and the cache invalidated again before HP's entry).
    // SAFETY: ICIALLU, a cache maintenance operation without side effects on memory.
    unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c5, 0", "dsb", "isb", in(reg) 0u32, options(nostack)) };
    set_sctlr((sctlr() & !(1 << 13)) | (1 << 12));
    for w in 0..8 {
        hw::crumb(w, 0);
    }
    hw::crumb(hw::crumb::MAGIC, u32::from_le_bytes(*b"P1LD"));
    hw::crumb(hw::crumb::STEP, step::START);
    platform::log("P1LD: start\n");
    if hw::take_secondary_flag() || platform::secondary_preset() {
        SECONDARY_TRIED.store(1, Ordering::Relaxed);
        platform::log("P1LD: the secondary boot came back\n");
    }
    platform::trap_test();

    platform::hp_once_preset();
    if hw::take_hp_once() {
        // The menu chose HP and reset the chip (cold): HP now, keys and the menu-on-reset rule
        // not consulted.
        hw::crumb(hw::crumb::STEP, step::HP_ONCE);
        platform::log("P1LD: HP once (chosen in the menu)\n");
        start_hp()
    }

    let m = platform::keys();
    let choice = keys::decide(&m);
    hw::crumb(hw::crumb::STEP, step::KEYS);
    hw::crumb(hw::crumb::KEYS, u32::from_le_bytes([m[4], m[5], m[6], m[7]]));
    hw::crumb(
        hw::crumb::CHOICE,
        match choice {
            Choice::Hp => 1,
            Choice::HpAfterRelease => 2,
            Choice::Usb => 3,
            Choice::Menu => 4,
        },
    );
    match choice {
        Choice::Usb => {
            platform::log("P1LD: key 2: USB loading mode\n");
            hw::crumb(hw::crumb::STEP, step::USB);
            rom_cpu_state();
            hw::usb_mode()
        }
        Choice::Menu => {
            platform::log("P1LD: key 3: the boot menu\n");
            boot_menu()
        }
        Choice::HpAfterRelease => {
            platform::log("P1LD: key 1: HP once it is up\n");
            // At most a few seconds, then HP anyway.
            for _ in 0..1000 {
                if !keys::down(&platform::keys(), KEY_1) {
                    break;
                }
                hw::spin(400_000);
            }
            start_hp()
        }
        Choice::Hp if keys::count(&m) == 0 && reset_pressed() => {
            hw::crumb(hw::crumb::CHOICE, 6);
            platform::log("P1LD: RESET pressed (--menu-on-reset): the boot menu\n");
            boot_menu()
        }
        Choice::Hp => start_hp(),
    }
}

/// `--menu-on-reset`: whether the installer's rule (off unless given; the configuration block)
/// says this start came from the RESET button. Only reads.
fn reset_pressed() -> bool {
    // SAFETY: the loader's own first page, as the ROM loaded it (never written at run time).
    let own: &[u8; DATA] = unsafe { &*(IMAGE_BASE as *const [u8; DATA]) };
    match Config::decode(&own[config::OFFSET..config::OFFSET + config::LEN]) {
        Ok(Config { menu_on_reset: Some(rule), .. }) => rule.matches(hw::reset_reading(rule.source)),
        _ => false,
    }
}

/// Keys up (at most about ten seconds), so the next system never sees one held.
fn wait_release() {
    for _ in 0..1000 {
        if keys::count(&platform::keys()) == 0 {
            return;
        }
        hw::spin(40_000);
    }
}

/// The boot menu (phase 4b, `prisme_g2_loader::menu`): Pr1sme's DRAM set-up, the picture, the
/// display, then the keys until a choice. Never returns.
fn boot_menu() -> ! {
    hw::crumb(hw::crumb::STEP, step::MENU);
    hw::dram_init();
    let fb = hw::framebuffer();
    let mut m = Menu::new();
    menu::render(fb, &m);
    hw::display_on();
    platform::log("P1LD: menu shown\n");
    loop {
        match m.scan(&platform::keys()) {
            Event::None => {}
            Event::Moved => menu::render(fb, &m),
            Event::Chosen(e) => {
                wait_release();
                match e {
                    Entry::Hp => {
                        platform::log("P1LD: menu: HP OS (HP once, cold reset)\n");
                        hw::display_off();
                        rom_cpu_state();
                        hw::hp_once_reset()
                    }
                    Entry::Pr1sme | Entry::Usb => {
                        platform::log("P1LD: menu: USB loading mode\n");
                        hw::crumb(hw::crumb::STEP, step::USB);
                        hw::display_off();
                        rom_cpu_state();
                        hw::usb_mode()
                    }
                    Entry::PowerOff => {
                        platform::log("P1LD: menu: power off\n");
                        hw::crumb(hw::crumb::STEP, step::POWER_OFF);
                        hw::power_off();
                        hw::ms(3000);
                        // Still running (on USB power, the PMIC keeps the rails on): say so.
                        platform::log("P1LD: still on after the power-off\n");
                        m.note = Some("Power off did not happen (on USB power?): choose again.");
                        menu::render(fb, &m);
                    }
                }
            }
        }
        hw::spin(40_000);
    }
}

fn start_hp() -> ! {
    // SAFETY: the loader's own first page, as the ROM loaded it (never written at run time).
    let own: &[u8; DATA] = unsafe { &*(IMAGE_BASE as *const [u8; DATA]) };
    hw::crumb(hw::crumb::STEP, step::CONFIG);
    let cfg = match Config::decode(&own[config::OFFSET..config::OFFSET + config::LEN]) {
        Ok(c) => c,
        Err(_) => {
            hw::crumb(hw::crumb::ERROR, 0x10);
            platform::log("P1LD: configuration refused\n");
            fallback()
        }
    };
    if cfg.hp_start == HpStart::Rom && SECONDARY_TRIED.load(Ordering::Relaxed) == 0 {
        platform::log("P1LD: configured for the ROM's start\n");
        fallback()
    }
    let Some(mut nand) = platform::nand() else {
        hw::crumb(hw::crumb::ERROR, 0x20);
        platform::log("P1LD: NAND controller not usable\n");
        fallback()
    };
    let Some(mut r) = Reader::new(&cfg) else { fallback() };
    hw::crumb(hw::crumb::STEP, step::SELF_TEST);
    let mut found = boot::self_test(&cfg, &mut r, &mut nand, own);
    while found.is_none() && platform::other_packing(&mut nand) {
        found = boot::self_test(&cfg, &mut r, &mut nand, own);
    }
    let Some(block) = found else {
        platform::end(&mut nand);
        hw::crumb(hw::crumb::ERROR, 0x30);
        platform::log("P1LD: self-test failed: the NAND reader is not trusted\n");
        fallback()
    };
    hw::crumb(hw::crumb::SELF_TEST, 0x100 | block);
    platform::log("P1LD: self-test ok\n");
    hw::crumb(hw::crumb::STEP, step::DBBT);
    let bad = match boot::load_dbbt(&cfg, &mut r, &mut nand) {
        Ok(b) => b,
        Err(_) => {
            platform::end(&mut nand);
            hw::crumb(hw::crumb::ERROR, 0x40);
            fallback()
        }
    };
    for (i, fw) in cfg.fw.iter().enumerate() {
        hw::crumb(hw::crumb::STEP, if i == 0 { step::FW1 } else { step::FW2 });
        let mut bus = hw::SocBus;
        match boot::load(*fw, &mut r, &mut nand, &mut bus, &bad, prisme_g2_loader::dcd::POLL_LIMIT) {
            Ok(entry) => {
                platform::end(&mut nand);
                hw::crumb(hw::crumb::ENTRY, entry);
                hw::crumb(hw::crumb::STEP, step::JUMP);
                platform::log(if i == 0 {
                    "P1LD: HP firmware 1 loaded, jumping\n"
                } else {
                    "P1LD: HP firmware 2 loaded, jumping\n"
                });
                rom_cpu_state();
                // SAFETY: the entry of the image just loaded and checked (inside it, in DRAM).
                unsafe { p1ld_jump(entry) }
            }
            Err(e) => {
                hw::crumb(hw::crumb::ERROR, error_code(i, e));
                platform::log(if i == 0 { "P1LD: HP firmware 1 refused\n" } else { "P1LD: HP firmware 2 refused\n" });
            }
        }
    }
    platform::end(&mut nand);
    fallback()
}

fn error_code(fw: usize, e: boot::BootError) -> u32 {
    use boot::BootError::*;
    let k = match e {
        Read(_) => 1,
        Uncorrectable(_) => 2,
        Dbbt => 3,
        Range => 4,
        Image(_) => 5,
        Dcd(_) => 6,
    };
    0x50 + 0x10 * fw as u32 + k
}

#[cfg(not(feature = "qemu-test"))]
mod platform {
    use prisme_g2_loader::keys::Matrix;

    use crate::hw::{self, Gpmi, Packing};

    pub fn log(_: &str) {}
    pub fn secondary_preset() -> bool {
        false
    }
    pub fn trap_test() {}
    pub fn hp_once_preset() {}
    pub fn keys() -> Matrix {
        hw::keys_now()
    }
    pub fn nand() -> Option<Gpmi> {
        Gpmi::begin()
    }
    pub fn end(n: &mut Gpmi) {
        n.end()
    }
    /// The self-test failed with four bytes per data-register read: try one.
    pub fn other_packing(n: &mut Gpmi) -> bool {
        if n.packing == Packing::Four {
            n.packing = Packing::One;
            true
        } else {
            false
        }
    }
}

#[cfg(feature = "qemu-test")]
mod platform {
    pub use crate::qemu::{end, hp_once_preset, keys, log, nand, other_packing, secondary_preset, trap_test};
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    hw::crumb(hw::crumb::ERROR, 0xEE);
    fallback()
}
