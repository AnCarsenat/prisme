//! Pr1sme's NAND chain-loader for the HP Prime G2: the first stage, the program the boot ROM
//! starts (phase 4a, and phase 4b's first stage).
//!
//! ```text
//! ROM ──> _start (SVC, IRQ/FIQ masked, own stack, .bss zeroed, own exception vectors)
//!         │ SRC_GPR9 0x20 + GPR10 bit 28 (USB loading mode asked for, e.g. reboot -s, not given
//!         │   by the ROM; not twice in a row) ─────────────> USB loading mode (GPR9/GPR10, warm reset)
//!         │ SRC_GPR10 bit 30 set? (the ROM's secondary boot came back here) -> remember, clear it
//!         │ "HP once" in SRC_GPR9 (the menu chose HP before this reset)? -> clear it, HP ─────┐
//!         │ keys (KPP, debounced; KPP, pads and clock put back)                              │
//!         ├─ 2 alone ────────────────────────────────────> USB loading mode (GPR9/GPR10, warm reset)
//!         ├─ 3 alone, or no key and the --menu-on-reset rule says RESET (off by default) ─> the
//!         │    boot menu: its image (the second stage, `menu_main.rs`) loaded from NAND into DRAM
//!         │    as HP's are (its DCD is Pr1sme's DRAM set-up) and checked, then started; no menu
//!         │    image installed, or any failure: USB loading mode                              │
//!         ├─ 4 alone ─> the ROM's GPMI set-up (read only) into SRC_GPR3..8 ─> USB loading mode
//!         ├─ 5 alone: the dry run: HP's start as below, but USB loading mode instead of the jump
//!         ├─ 1 alone: wait until it is up (at most ~10 s) ─┐                                  │
//!         └─ nothing / anything else ──────────────────────┤ <────────────────────────────────┘
//!                                                          v
//!            HP: the configuration block (from HP's FCB, written by the installer) checked;
//!            [config: ROM start] -> the ROM's secondary boot
//!            GPMI reads proven: the loader's own first page read back from NAND
//!            DBBT; HP's firmware 1, else 2: headers, DCD, copy, SRC_GPR3..8 cleared, jump in the
//!            ROM's CPU state
//!            nothing worked -> USB loading mode, the breadcrumb kept for read-crumbs.sh: never a
//!            hang, never HP half-started (install-design §9.6: no longer the ROM's secondary
//!            boot, whose start hid the breadcrumb)
//! ```
//!
//! Any CPU exception lands in the same fallback (the menu has its own: USB loading mode). The image the ROM
//! loads stays within one 18 KiB unit (9 NAND pages) and its memory below 0x0090F760, as 4a's: the
//! 4b incident (install-design §9). The loader writes no NAND, fuse or PMIC register; the
//! breadcrumb is in `SRC_GPR3..8` ([`hw::crumb`]).
//!
//! A RAM test (`tools/g2/install/try-loader.sh`) runs the RAM-TEST build of this file (feature
//! `ramtest`, marked, never installed) with configuration word 24 set: the image came over USB
//! (the ROM's serial downloader), the NAND holds HP's own layout: the GPMI is started by the loader
//! ([`hw::Gpmi::begin`]: only this build has the start-up), the NAND reader is proven on HP's
//! firmware 1's first page (it decodes, with an IVT) instead of the loader's own page, a failure
//! leaves its full evidence in the breadcrumb (`prisme_g2_loader::evidence`), every fallback is
//! the USB loading mode (where try-loader.sh reads the breadcrumb); the boot menu is not opened
//! (no menu image in the NAND: the USB loading mode), try-loader.sh tests the menu image on its own.
//!
//! Before the jump to HP all six breadcrumb words are cleared (HP sees them as at power-on, as
//! #90's loader left them; #92 left a record in `SRC_GPR8`, install-design §9.6).

#![no_std]
#![no_main]

mod cpu;
// One hardware file for both stages (`tools/g2/check` holds it to its rules as one): the display
// half is the menu's, and the test build replaces the KPP and GPMI with QEMU stand-ins.
#[allow(dead_code)]
mod hw;
#[cfg(feature = "qemu-test")]
mod qemu;

use core::arch::global_asm;
use core::sync::atomic::{AtomicU32, Ordering};

use prisme_g2_loader::boot::Nand;
use prisme_g2_loader::boot::{self, Reader};
use prisme_g2_loader::config::{self, Config, HpStart};
use prisme_g2_loader::keys::{self, Choice, KEY_1};
use prisme_g2_loader::page::DATA;

use hw::step;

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
    // Before anything else: the swap position put back (p1ld_swap_fix, below); then at once the
    // trail's entry event (hw::p1ld_trail_start: no static used, so before .bss is zeroed).
    "    bl    p1ld_swap_fix",
    "    bl    p1ld_trail_start",
    "    ldr   r0, =__bss_start",
    "    ldr   r1, =__bss_end",
    "    mov   r2, #0",
    "1:  cmp   r0, r1",
    "    strlo r2, [r0], #4",
    "    blo   1b",
    "    bl    loader_main",
    "2:  b     2b",
);

// (Emitted before the vectors: their 32-byte alignment then needs no padding after _start.)
global_asm!(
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
    "    bx    r4",
);

// The exception vectors: every exception to loader_exception, in SVC mode on the loader's stack.
// The production build has no room for more (8 bytes left of its 9 pages); the RAM-test build's
// vectors also pass the exception's mode, return address and fault status and address
// (install-design §9.7: RAM test 3's 0xE0 said nothing more).
#[cfg(not(feature = "ramtest"))]
global_asm!(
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
);

#[cfg(feature = "ramtest")]
global_asm!(
    ".section .text.p1ld_vectors",
    ".balign 32",
    ".global p1ld_vectors",
    "p1ld_vectors:",
    "    b p1ld_exc",  // reset
    "    b p1ld_exc",  // undefined instruction
    "    b p1ld_exc",  // SVC
    "    b p1ld_pabt", // prefetch abort
    "    b p1ld_exc",  // data abort
    "    b p1ld_exc",  // (unused)
    "    b p1ld_exc",  // IRQ
    "    b p1ld_exc",  // FIQ
    // loader_exception(cpsr, lr, fsr, far): the exception's mode (its CPSR), its return address
    // (that mode's LR), the fault status and address: IFSR, bit 13 set (a prefetch abort; then
    // the address is the faulting instruction, LR - 4, and `far` is not meaningful), or DFSR/DFAR
    // (meaningful for a data abort only).
    "p1ld_pabt:",
    "    mrc   p15, 0, r2, c5, c0, 1", // IFSR (IFAR is the return address - 4: not read)
    "    orr   r2, r2, #0x2000",
    "    b     4f",
    "p1ld_exc:",
    "    mrc   p15, 0, r2, c5, c0, 0", // DFSR
    "    mrc   p15, 0, r3, c6, c0, 0", // DFAR
    "4:  cpsid if",
    "    mrs   r0, cpsr",
    "    mov   r1, lr",
    "    bic   r12, r0, #0x1f",
    "    orr   r12, r12, #0x13", // SVC
    "    msr   cpsr_c, r12",
    "    ldr   sp, =__stack_top",
    "    bl    loader_exception",
    "3:  b     3b",
);

// p1ld_swap_fix (install-design §9.8), called first by _start, in the same section (below the
// first page's swap position, link.x): the image's two bytes at the marker swap's position of each
// of its 9 pages, as the installer recorded them (configuration words 25..29 under the tag in word
// 30, `config::swap_fix`), written back over what the ROM loaded there: right whether or not the
// ROM swapped them back. Nothing without the tag. Uses r0..r3 only, no stack. The RAM-test build
// comes over USB (no NAND page, no swap) and has no room: there it returns at once.
#[cfg(not(feature = "ramtest"))]
global_asm!(
    ".section .text._start",
    ".global p1ld_swap_fix",
    "p1ld_swap_fix:",
    "    ldr   r0, =0x00907440", // the configuration block (IMAGE_BASE + config::OFFSET)
    "    ldr   r1, [r0, #120]",  // word 30
    "    ldr   r2, =0x58465753", // config::SWAP_FIX_TAG, "SWFX"
    "    cmp   r1, r2",
    "    bne   6f",
    "    ldrh  r1, [r0, #40]", // word 10 bits 0..15: the swap's payload byte
    "    add   r1, r1, r0",
    "    sub   r1, r1, #0x440", // its address in page 0
    "    add   r0, r0, #100",   // word 25 (config::SWAP_FIX_WORD)
    "    mov   r2, #9",         // config::SWAP_FIX_PAGES
    "5:  ldrb  r3, [r0], #1",
    "    strb  r3, [r1]",
    "    ldrb  r3, [r0], #1",
    "    strb  r3, [r1, #1]",
    "    add   r1, r1, #2048",
    "    subs  r2, r2, #1",
    "    bne   5b",
    "6:  bx    lr",
    ".global p1ld_start_end",
    "p1ld_start_end:",
);

#[cfg(feature = "ramtest")]
global_asm!(
    ".section .text._start",
    ".global p1ld_swap_fix",
    "p1ld_swap_fix:",
    "    bx    lr",
    ".global p1ld_start_end",
    "p1ld_start_end:",
);

extern "C" {
    static p1ld_vectors: u8;
    fn p1ld_jump(entry: u32) -> !;
}

/// The loader's image in the on-chip RAM (link.x).
const IMAGE_BASE: usize = 0x0090_7000;

/// Whether the ROM's secondary boot already came back to the loader (`--hp-start rom`).
static SECONDARY_TRIED: AtomicU32 = AtomicU32::new(0);
/// 5 held: the dry run (HP's start without the jump).
static DRY_RUN: AtomicU32 = AtomicU32::new(0);
/// SCTLR and VBAR as the ROM left them (put back before HP's entry).
static ROM_SCTLR: AtomicU32 = AtomicU32::new(0);
static ROM_VBAR: AtomicU32 = AtomicU32::new(0);

/// Puts the CPU state the loader changed back as the ROM left it.
fn rom_cpu_state() {
    cpu::rom_state(ROM_SCTLR.load(Ordering::Relaxed), ROM_VBAR.load(Ordering::Relaxed));
}

/// Nothing of HP's could be started by the loader: the USB loading mode, the breadcrumb kept
/// (a warm reset), so that `read-crumbs.sh` reads why at once and the computer can uninstall
/// without opening the case. (Until #92 this was the ROM's secondary boot first: on the owner's
/// G2 RESET is a power-on reset, so a failure that ended in HP's start left nothing to read;
/// install-design §9.6.)
fn fallback() -> ! {
    rom_cpu_state();
    hw::crumb_step(step::USB);
    platform::log("P1LD: USB loading mode\n");
    hw::usb_mode()
}

#[cfg(not(feature = "ramtest"))]
#[no_mangle]
extern "C" fn loader_exception() -> ! {
    hw::crumb(hw::crumb::ERROR, 0xE0);
    hw::crumb_step(step::EXCEPTION);
    platform::log("P1LD: CPU exception\n");
    fallback()
}

/// The RAM-test build: where (`evidence::exception_word`): word 2 the mode and fault status, word
/// 3 the return address, word 4 the fault address.
#[cfg(feature = "ramtest")]
#[no_mangle]
extern "C" fn loader_exception(cpsr: u32, lr: u32, fsr: u32, far: u32) -> ! {
    hw::crumb(hw::crumb::ERROR, prisme_g2_loader::evidence::exception_word(cpsr, fsr));
    hw::crumb(hw::crumb::KEYS, lr);
    hw::crumb(hw::crumb::GPR10_AT_ENTRY, far);
    hw::crumb_step(step::EXCEPTION);
    platform::log("P1LD: CPU exception\n");
    fallback()
}

#[no_mangle]
extern "C" fn loader_main() -> ! {
    let rom_sctlr = cpu::sctlr();
    ROM_SCTLR.store(rom_sctlr, Ordering::Relaxed);
    ROM_VBAR.store(cpu::vbar(), Ordering::Relaxed);
    // SAFETY: the address of the vector table (32-byte aligned, link.x / .balign).
    cpu::set_vbar(unsafe { &p1ld_vectors as *const u8 as u32 });
    // V = 0: vectors at VBAR; I = 1: the instruction cache on (no MMU needed; invalidated first,
    // and SCTLR is put back and the cache invalidated again before HP's entry).
    // SAFETY: ICIALLU, a cache maintenance operation without side effects on memory.
    unsafe { core::arch::asm!("mcr p15, 0, {}, c7, c5, 0", "dsb", "isb", in(reg) 0u32, options(nostack)) };
    cpu::set_sctlr((rom_sctlr & !(1 << 13)) | (1 << 12));
    // This start's breadcrumb. (Until this version word 5 kept the previous start's record; on
    // the owner's G2 RESET is a power-on reset, which clears it, and every failure now ends in
    // the USB loading mode with the breadcrumb readable at once: install-design §9.6.)
    hw::crumbs_clear();
    // (The trail was begun by _start, install-design §9.10.)
    hw::crumb_flags(prisme_g2_loader::evidence::entry(rom_sctlr, hw::r32(prisme_g2_loader::regs::SRC_GPR10)));
    hw::crumb_step(step::START);
    platform::log("P1LD: start\n");
    // `reboot -s` (or the loader's own USB loading mode) asked the ROM for its serial downloader,
    // and the ROM booted the NAND instead: the USB loading mode now, never HP over the DRAM set-up
    // Linux left (a hang, nothing on USB). Not in a RAM test (it comes from the serial downloader,
    // whose request is still in the registers).
    platform::usb_request_preset();
    if !RAMTEST_BUILD && hw::usb_request_pending() {
        hw::crumb_step(step::USB_REQUEST);
        platform::log("P1LD: USB loading mode asked for before the reset\n");
        fallback()
    }
    if hw::take_secondary_flag() || platform::secondary_preset() {
        SECONDARY_TRIED.store(1, Ordering::Relaxed);
        platform::log("P1LD: the secondary boot came back\n");
    }
    platform::trap_test();

    platform::hp_once_preset();
    if hw::take_hp_once() {
        // The menu chose HP and reset the chip (cold): HP now, keys and the menu-on-reset rule
        // not consulted.
        hw::crumb_step(step::HP_ONCE);
        platform::log("P1LD: HP once (chosen in the menu)\n");
        start_hp()
    }

    let (m, scan) = platform::keys();
    let choice = keys::decide(&m);
    hw::crumb_step(step::KEYS);
    hw::crumb(hw::crumb::KEYS, u32::from_le_bytes([m[4], m[5], m[6], m[7]]));
    hw::crumb(hw::crumb::CHOICE, hw::keys_word(choice as u32, &m, scan));
    match choice {
        // 4: the USB loading mode, the choice in the breadcrumb (until #99 it first read the ROM's
        // GPMI set-up into it; that room went to the DMA reader, and tools/g2/probe reads any
        // register from the computer: install-design §9.10).
        Choice::Usb | Choice::Facts => {
            platform::log("P1LD: key 2 (or 4): USB loading mode\n");
            // A start that stopped before (a stall: black screen, then RESET) left its trail: its
            // last events into words 3..5, readable even if the serial downloader uses that RAM.
            hw::trail_report();
            hw::crumb_step(step::USB);
            rom_cpu_state();
            hw::usb_mode()
        }
        Choice::Menu => {
            platform::log("P1LD: key 3: the boot menu\n");
            open_menu()
        }
        // (Not in the RAM-test build: the serial downloader's GPMI is not the NAND boot's, and a
        // RAM test has no installed HP start to rehearse; 4 and 5 give the USB loading mode.)
        Choice::DryRun if RAMTEST_BUILD => {
            hw::crumb_step(step::USB);
            rom_cpu_state();
            hw::usb_mode()
        }
        Choice::DryRun => {
            platform::log("P1LD: key 5: dry run of HP's start\n");
            DRY_RUN.store(1, Ordering::Relaxed);
            start_hp()
        }
        Choice::HpAfterRelease => {
            platform::log("P1LD: key 1: HP once it is up\n");
            // At most a few seconds, then HP anyway.
            for _ in 0..1000 {
                if !keys::down(&platform::keys().0, KEY_1) {
                    break;
                }
                hw::spin(400_000);
            }
            start_hp()
        }
        // (Not in a RAM test: it has no menu image.)
        Choice::Hp if !RAMTEST_BUILD && keys::count(&m) == 0 && reset_pressed() => {
            hw::crumb(hw::crumb::CHOICE, hw::keys_word(6, &m, scan));
            platform::log("P1LD: RESET pressed (--menu-on-reset): the boot menu\n");
            open_menu()
        }
        Choice::Hp => start_hp(),
    }
}

/// `--menu-on-reset`: whether the installer's rule (off unless given; the configuration block)
/// says this start came from the RESET button. Only reads.
fn reset_pressed() -> bool {
    match config() {
        Ok(Config { menu_on_reset: Some(rule), .. }) => rule.matches(hw::reset_reading(rule.source)),
        _ => false,
    }
}

/// The configuration block in the loader's own first page.
fn config() -> Result<Config, config::ConfigError> {
    // SAFETY: the loader's own first page, as the ROM loaded it (never written at run time).
    let own: &[u8; DATA] = unsafe { &*(IMAGE_BASE as *const [u8; DATA]) };
    Config::decode(&own[config::OFFSET..config::OFFSET + config::LEN])
}

/// Word `w` of the configuration block as the loader finds it in memory.
#[cfg(not(feature = "ramtest"))]
fn own_word(w: usize) -> u32 {
    // SAFETY: inside the loader's own image (never written at run time), aligned.
    unsafe { core::ptr::read_volatile((IMAGE_BASE + config::OFFSET + 4 * w) as *const u32) }
}

/// The USB loading mode after a failure on the way to the menu (as 4a gave for 3 held).
fn menu_failed(e: u32, why: &str) -> ! {
    hw::crumb(hw::crumb::ERROR, e);
    platform::log(why);
    hw::crumb_step(step::USB);
    rom_cpu_state();
    hw::usb_mode()
}

/// The NAND reader proven: the self-test (the loader's own first page read back from NAND) finds
/// its block. A RAM test proves it on HP's firmware 1's first page instead (it decodes, clean or
/// corrected, with an IVT; the loader is not in the NAND then): block 0. On failure: the code
/// `0x30 |` the outcome, the evidence in the breadcrumb (`prisme_g2_loader::evidence`), and the
/// controller put back. (Until #98 a second way, one byte per data-register read, followed: it
/// could not run after a read that stopped in the controller, RUN still set; gone.)
/// The RAM-test build (feature `ramtest`, `tools/g2/install/build-loader.sh`): the GPMI start-up
/// and the full evidence, the RAM test's proof always, no menu image loaded (a RAM test has none
/// in the NAND); never installable (`P1LD_RAMTEST_BUILD`, refused by `tools/g2/install`). The
/// production build has the NAND boot's paths only.
const RAMTEST_BUILD: bool = cfg!(feature = "ramtest");
/// The full evidence of a failed NAND reader (the raw page, the GPMI and its clocks:
/// `prisme_g2_loader::evidence`, tested on the host): the RAM-test build's only. The production
/// and QEMU test builds record the codes (`0x2x`, `0x30 |` the outcomes; the QEMU test checks them).
const FULL_EVIDENCE: bool = cfg!(feature = "ramtest");

/// Marks the RAM-test build: `tools/g2/install` refuses to install it (it makes only the RAM
/// test's image of it).
#[cfg(feature = "ramtest")]
#[no_mangle]
#[used]
pub static P1LD_RAMTEST_BUILD: [u8; 16] = *b"P1LD-RAMTEST!!!!";

/// Whether this start is a RAM test (the proof on HP's image, every fallback the USB loading mode).
fn ram_test(cfg: &Config) -> bool {
    RAMTEST_BUILD || (cfg!(not(feature = "ramtest")) && cfg.ram_test)
}

fn prove(cfg: &Config, r: &mut Reader, nand: &mut platform::Flash) -> Result<u32, u32> {
    hw::crumb_step(step::SELF_TEST);
    // SAFETY: the loader's own first page, as the ROM loaded it (never written at run time).
    let own: &[u8; DATA] = unsafe { &*(IMAGE_BASE as *const [u8; DATA]) };
    let res = if ram_test(cfg) { boot::prove_on_hp(cfg, r, nand) } else { boot::self_test(cfg, r, nand, own) };
    let o = match res {
        Ok(block) => {
            hw::crumb(hw::crumb::ERROR, 0x100 | block);
            platform::log("P1LD: self-test ok\n");
            return Ok(block);
        }
        Err(o) => o,
    };
    let mut code = 0x30 | o;
    if FULL_EVIDENCE {
        let stat = platform::stat(nand);
        if o <= boot::outcome::BUSY_AFTER || o == boot::outcome::DMA_ERROR {
            // The read stopped in the controller: the page cannot be read again; the DMA
            // descriptor it stopped on, the controller's state machines and counters instead.
            let (d2, d3) = platform::debug(nand);
            code = prisme_g2_loader::evidence::stall_word(code, platform::got(nand, o));
            hw::crumb(hw::crumb::KEYS, d2);
            hw::crumb(hw::crumb::PREVIOUS, d3);
        } else {
            // The page read again, raw.
            let page = if ram_test(cfg) { cfg.fw[0].start } else { 1 };
            if nand.read_raw(page, &mut r.raw) {
                use prisme_g2_loader::evidence::{ivt_word, raw_counts};
                // (The BCH survey of each block, bits 23..12, is no longer recorded: room for the
                // DMA reader; install-design §9.10.)
                code |= raw_counts(&r.raw) << 24;
                hw::crumb(hw::crumb::KEYS, ivt_word(&r.layout, &r.raw));
            }
        }
        platform::evidence(stat);
    }
    platform::end(nand);
    Err(code)
}

/// The boot menu (phase 4b): its image, the second stage, loaded from the block the self-test
/// found into DRAM and checked against the configuration, then started; on any failure the USB
/// loading mode (as 4a gave for 3 held). Never returns.
fn open_menu() -> ! {
    hw::crumb_step(step::MENU);
    from_nand(true)
}

fn start_hp() -> ! {
    // (#99's cold reset first, after a warm reset with the DRAM controller set up, is gone: a cold
    // reset does not restart the owner's G2, install-design §9.10. HP's own restarts are warm.)
    hw::crumb_step(step::CONFIG);
    from_nand(false)
}

/// What failed on the way: the USB loading mode (for HP through [`fallback`]).
fn failed(menu: bool, e: u32, why: &str) -> ! {
    if menu {
        menu_failed(e, why)
    }
    if e != 0 {
        hw::crumb(hw::crumb::ERROR, e);
    }
    platform::log(why);
    fallback()
}

/// HP's start (`menu` false) or the boot menu's (`menu` true), both from the NAND, with one reader
/// (its ~6 KiB once on the stack).
fn from_nand(menu: bool) -> ! {
    let Ok(cfg) = config() else {
        // The block as found in memory (install-design §9.8; not in the RAM-test build, which
        // has no room and comes over USB): word 3 its magic, word 4 its version, word 5 its stored
        // checksum XOR the one computed now (0: the checksum holds); crumbs.py names the check.
        #[cfg(not(feature = "ramtest"))]
        {
            // SAFETY: the loader's own first page, as the ROM loaded it (never written at run time).
            let own: &[u8; DATA] = unsafe { &*(IMAGE_BASE as *const [u8; DATA]) };
            hw::crumb(hw::crumb::KEYS, own_word(0));
            hw::crumb(hw::crumb::GPR10_AT_ENTRY, own_word(1));
            hw::crumb(hw::crumb::PREVIOUS, own_word(31) ^ config::checksum(&own[config::OFFSET..]));
        }
        failed(menu, 0x10, "P1LD: configuration refused\n")
    };
    if menu {
        if cfg.menu.is_none() {
            menu_failed(0x11, "P1LD: no menu image installed: USB loading mode\n")
        }
        if ram_test(&cfg) {
            // A RAM test brings no menu image: try-loader.sh tests the menu image on its own.
            menu_failed(0x12, "P1LD: RAM test: no menu image in the NAND: USB loading mode\n")
        }
    } else if !RAMTEST_BUILD && cfg.hp_start == HpStart::Rom && DRY_RUN.load(Ordering::Relaxed) == 0 {
        // `--hp-start rom`: the ROM's own secondary boot (Firmware 2 of the new FCB, HP's
        // firmware 1), the GPMI never touched (as #90's loader, whose refused configuration always
        // ended there: install-design §9.9). If it comes back here, the USB loading mode (not the
        // loader's own reader).
        if SECONDARY_TRIED.load(Ordering::Relaxed) != 0 {
            failed(false, 0x13, "P1LD: the ROM's secondary boot came back: USB loading mode\n")
        }
        hw::crumb_step(step::SECONDARY);
        platform::log("P1LD: configured for the ROM's start: secondary boot\n");
        rom_cpu_state();
        hw::secondary_boot()
    }
    let mut nand = match platform::nand() {
        Ok(n) => n,
        Err(e) => {
            if FULL_EVIDENCE {
                platform::evidence(0);
            }
            failed(menu, e, "P1LD: NAND controller not usable\n")
        }
    };
    let Some(mut r) = Reader::new(&cfg) else { failed(menu, 0x21, "P1LD: no reader for this layout\n") };
    let block = match prove(&cfg, &mut r, &mut nand) {
        Ok(b) => b,
        Err(e) => failed(menu, e, "P1LD: self-test failed: the NAND reader is not trusted\n"),
    };
    let mut bus = hw::SocBus;
    if menu {
        let res = boot::load_menu(&cfg, block, &mut r, &mut nand, &mut bus, prisme_g2_loader::dcd::POLL_LIMIT);
        platform::end(&mut nand);
        match res {
            Ok(entry) => {
                hw::crumb_step(step::MENU_JUMP);
                platform::log("P1LD: menu image loaded, starting it\n");
                let pages = cfg.menu.map_or(0, |m| m.pages);
                cpu::clean_dcache(boot::MENU_BASE, pages * DATA as u32);
                // The menu sets its own vectors; it ends only in resets or the power-off, which put
                // the CPU back in its reset state: no need of the ROM's here.
                hw::mark(entry);
                // SAFETY: the menu image just loaded and checked (its hash), its entry inside it.
                unsafe { p1ld_jump(entry) }
            }
            Err(e) => menu_failed(0x70 | (error_code(0, e) & 0xf), "P1LD: menu image refused: USB loading mode\n"),
        }
    }
    hw::crumb_step(step::DBBT);
    let bad = match boot::load_dbbt(&cfg, &mut r, &mut nand) {
        Ok(b) => b,
        Err(_) => {
            platform::end(&mut nand);
            failed(false, 0x40, "P1LD: DBBT refused\n")
        }
    };
    for (i, fw) in cfg.fw.iter().enumerate() {
        hw::crumb_step(if i == 0 { step::FW1 } else { step::FW2 });
        match boot::load(*fw, &mut r, &mut nand, &mut bus, &bad, prisme_g2_loader::dcd::POLL_LIMIT) {
            Ok(entry) => {
                platform::end(&mut nand);
                hw::crumb_step(step::JUMP);
                platform::log(if i == 0 {
                    "P1LD: HP firmware 1 loaded, jumping\n"
                } else {
                    "P1LD: HP firmware 2 loaded, jumping\n"
                });
                rom_cpu_state();
                if !RAMTEST_BUILD && DRY_RUN.load(Ordering::Relaxed) != 0 {
                    // 5 held: everything but the jump; the breadcrumb says which firmware.
                    hw::crumb(hw::crumb::KEYS, i as u32 + 1);
                    hw::crumb_step(step::DRY_RUN);
                    platform::log("P1LD: dry run: USB loading mode instead of the jump\n");
                    hw::usb_mode()
                }
                // HP sees SRC_GPR3..8 as at power-on (as #90's loader left them: install-design
                // §9.6).
                hw::crumbs_clear();
                hw::mark(entry);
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
        Menu => 7,
    };
    0x50 + 0x10 * fw as u32 + k
}

#[cfg(not(feature = "qemu-test"))]
mod platform {
    use prisme_g2_loader::keys::Matrix;

    use crate::hw::{self, Gpmi};

    pub type Flash = Gpmi;
    pub fn log(_: &str) {}
    pub fn secondary_preset() -> bool {
        false
    }
    pub fn trap_test() {}
    pub fn hp_once_preset() {}
    pub fn usb_request_preset() {}
    pub fn keys() -> (Matrix, u32) {
        hw::keys_now()
    }
    pub fn nand() -> Result<Gpmi, u32> {
        hw::gpmi_begin()
    }
    pub fn stat(n: &Gpmi) -> u32 {
        n.stat
    }
    /// The DMA descriptor the failed read stopped on (`gpmi::Gpmi::got`).
    pub fn got(n: &Gpmi, _: u32) -> u32 {
        n.got
    }
    #[cfg(feature = "ramtest")]
    pub fn debug(_: &Gpmi) -> (u32, u32) {
        hw::gpmi_debug()
    }
    #[cfg(not(feature = "ramtest"))]
    pub fn debug(_: &Gpmi) -> (u32, u32) {
        (0, 0)
    }
    pub fn evidence(stat: u32) {
        hw::gpmi_evidence(stat)
    }
    pub fn end(n: &mut Gpmi) {
        n.end()
    }
}

#[cfg(feature = "qemu-test")]
mod platform {
    pub use crate::qemu::{
        debug, end, evidence, got, hp_once_preset, keys, log, nand, secondary_preset, stat, trap_test,
        usb_request_preset, RamNand as Flash,
    };
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    hw::crumb(hw::crumb::ERROR, 0xEE);
    fallback()
}
