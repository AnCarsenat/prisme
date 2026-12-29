//! Pr1sme's boot menu for the HP Prime G2 (phase 4b): the loader's second stage, in DRAM.
//!
//! ```text
//! first stage (3 held, or --menu-on-reset) ──> this image loaded into DRAM from blocks 0..3,
//!     its DCD (Pr1sme's DRAM set-up) run, checked (hash), entered with p1ld_jump
//! (a RAM test: the ROM's serial downloader runs its DCD, loads it and enters it, try-loader.sh)
//!   └─> _start (SVC, IRQ/FIQ masked, own stack in DRAM, .bss zeroed, own exception vectors)
//!       the picture (prisme_g2_loader::menu) in the framebuffer, the display on, then the keys:
//!       ├─ HP OS ──────────> "HP once" in SRC_GPR9, a cold reset (the first stage then starts HP)
//!       ├─ Pr1sme, USB ────> USB loading mode (GPR9/GPR10, warm reset)
//!       └─ Power off ──────> SNVS_LPCR DP_EN | TOP (still on, on USB power: says so, stays)
//! ```
//!
//! Any CPU exception: the USB loading mode. Everything here ends in a reset or the power-off,
//! which put the CPU back in its reset state. The menu writes no NAND, fuse or PMIC register;
//! of the SNVS only `SNVS_LPCR` DP_EN | TOP ([`prisme_g2_loader::regs`]); its hardware is the
//! first stage's `hw.rs` (one file, `tools/g2/check`).

#![no_std]
#![no_main]

// Shared with the first stage, which uses more of it.
#[allow(dead_code)]
mod cpu;
// One hardware file for both stages (`tools/g2/check` holds it to its rules as one): the GPMI
// half is the first stage's, and the test build replaces the KPP with a QEMU stand-in.
#[allow(dead_code)]
mod hw;
#[cfg(feature = "qemu-test")]
#[allow(dead_code)]
mod qemu;

use core::arch::global_asm;

use hw::step;
use prisme_g2_loader::keys;
use prisme_g2_loader::menu::{self, Entry, Event, Menu};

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
    "    bl    menu_main",
    "2:  b     2b",
    "",
    ".section .text.menu_vectors",
    ".balign 32",
    ".global menu_vectors",
    "menu_vectors:",
    "    b menu_exc", // reset
    "    b menu_exc", // undefined instruction
    "    b menu_exc", // SVC
    "    b menu_exc", // prefetch abort
    "    b menu_exc", // data abort
    "    b menu_exc", // (unused)
    "    b menu_exc", // IRQ
    "    b menu_exc", // FIQ
    "menu_exc:",
    "    cpsid if",
    "    mrs   r0, cpsr",
    "    bic   r0, r0, #0x1f",
    "    orr   r0, r0, #0x13",
    "    msr   cpsr_c, r0",
    "    ldr   sp, =__stack_top",
    "    bl    menu_exception",
    "3:  b     3b",
);

extern "C" {
    static menu_vectors: u8;
}

#[no_mangle]
extern "C" fn menu_exception() -> ! {
    hw::crumb(hw::crumb::ERROR, 0xE1);
    hw::crumb_step(step::EXCEPTION);
    platform::log("P1LD: menu: CPU exception: USB loading mode\n");
    hw::usb_mode()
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

#[no_mangle]
extern "C" fn menu_main() -> ! {
    // SAFETY: the address of the vector table (32-byte aligned, .balign).
    cpu::set_vbar(unsafe { &menu_vectors as *const u8 as u32 });
    // V = 0: vectors at VBAR; I = 1: the instruction cache on (invalidated first).
    // SAFETY: ICIALLU, a cache maintenance operation without side effects on memory.
    unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c5, 0", "dsb", "isb", in(reg) 0u32, options(nostack)) };
    cpu::set_sctlr((cpu::sctlr() & !(1 << 13)) | (1 << 12));
    // The first stage's flags (word 0 bits 8..15) kept in the menu's steps.
    hw::crumb_flags(hw::crumb_read(hw::crumb::STEP));
    hw::crumb_step(step::MENU_RUN);
    platform::log("P1LD: menu image running\n");
    let fb = hw::framebuffer();
    let mut m = Menu::new();
    menu::render(fb, &m);
    hw::display_on();
    hw::crumb_step(step::MENU_SHOWN);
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
                        hw::crumb_step(step::HP_ONCE);
                        hw::display_off();
                        hw::hp_once_reset()
                    }
                    Entry::Pr1sme | Entry::Usb => {
                        platform::log("P1LD: menu: USB loading mode\n");
                        hw::crumb_step(step::USB);
                        hw::display_off();
                        hw::usb_mode()
                    }
                    Entry::PowerOff => {
                        platform::log("P1LD: menu: power off\n");
                        hw::crumb_step(step::POWER_OFF);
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

#[cfg(not(feature = "qemu-test"))]
mod platform {
    use prisme_g2_loader::keys::Matrix;

    pub fn log(_: &str) {}
    pub fn keys() -> Matrix {
        crate::hw::keys_now().0
    }
}

#[cfg(feature = "qemu-test")]
mod platform {
    pub use crate::qemu::log;
    pub fn keys() -> prisme_g2_loader::keys::Matrix {
        crate::qemu::keys().0
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    hw::crumb(hw::crumb::ERROR, 0xEF);
    hw::usb_mode()
}
