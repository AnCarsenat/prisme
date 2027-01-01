//! Pr1sme's boot menu for the HP Prime G2 (phase 4b): the loader's second stage, in DRAM.
//!
//! ```text
//! first stage (3 held, or --menu-on-reset) ──> this image loaded into DRAM from blocks 0..3,
//!     its DCD (Pr1sme's DRAM set-up) run, checked (hash), entered with p1ld_jump
//! (a RAM test: the ROM's serial downloader runs its DCD, loads it and enters it, try-loader.sh)
//!   └─> _start (SVC, IRQ/FIQ masked, own stack in DRAM, .bss zeroed, own exception vectors)
//!       the picture (prisme_g2_loader::menu) in the framebuffer, the display on, then the keys:
//!       ├─ HP OS ──────────> "HP once" in SRC_GPR9, a cold reset (the first stage then starts HP)
//!       ├─ Pr1sme ─────────> Pr1sme from the NAND region (install-design §10): the header, every
//!       │                    part loaded into DRAM and its SHA-256 checked, then U-Boot (as after a
//!       │                    RAM boot); no Pr1sme there or any failure: USB loading mode
//!       ├─ USB ────────────> USB loading mode (the USB port detached and reset if the ROM left it
//!       │                    running, `usb_detach`; GPR9/GPR10, warm reset)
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
mod mmu;
#[cfg(feature = "qemu-test")]
#[allow(dead_code)]
mod qemu;

use core::arch::global_asm;
use core::sync::atomic::{AtomicBool, Ordering};

use hw::step;
use prisme_g2_loader::boot::Reader;
use prisme_g2_loader::config::{self, Config};
use prisme_g2_loader::keys;
use prisme_g2_loader::menu::{self, Entry, Event, Menu};
use prisme_g2_loader::osimage;
use prisme_g2_loader::page::{self, DATA};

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

// menu_jump(entry): U-Boot's entry in the ROM's CPU state, as the first stage's p1ld_jump: IRQ/FIQ
// masked, SVC (the menu runs in it), the MMU and the data cache turned off, then the whole data
// cache cleaned and invalidated by set/way (mmu.rs: registers only, no memory access once the
// cache is off, so no stale line can be written back later), the instruction cache, branch
// predictor and TLBs invalidated (U-Boot was just written to DRAM), r0-r3 zero.
global_asm!(
    ".section .text.menu_jump",
    ".global menu_jump",
    "menu_jump:",
    "    mov   r6, r0",
    "    cpsid if",
    "    mrc   p15, 0, r0, c1, c0, 0",
    "    bic   r0, r0, #(1 << 0)", // M
    "    bic   r0, r0, #(1 << 2)", // C
    "    mcr   p15, 0, r0, c1, c0, 0",
    "    isb",
    "    mov   r12, #1", // clean and invalidate
    "    bl    menu_dcache_setway",
    "    mov   r0, #0",
    "    mcr   p15, 0, r0, c8, c7, 0", // TLBIALL
    "    mcr   p15, 0, r0, c7, c5, 0", // ICIALLU
    "    mcr   p15, 0, r0, c7, c5, 6", // BPIALL
    "    dsb",
    "    isb",
    "    mov   r1, #0",
    "    mov   r2, #0",
    "    mov   r3, #0",
    "    bx    r6",
    "    bx    r6",
);

extern "C" {
    static menu_vectors: u8;
    fn menu_jump(entry: u32) -> !;
}

/// The first stage's image in the on-chip RAM (its configuration block: HP's FCB layout, which the
/// NAND region is written with). The first stage loaded this menu and is still there.
const FIRST_STAGE: usize = 0x0090_7000;

/// Whether the first stage loaded and started this menu: its breadcrumb's step at the menu's
/// entry is `MENU_JUMP` (kept in `SRC_GPR3`), set by [`menu_main`] before anything else. Not when
/// the ROM's serial downloader started it (a RAM test, try-loader.sh step 4): the on-chip RAM may
/// then still hold an earlier first stage's image and configuration (the RAM test's own step 2),
/// and the NAND controller is not as a NAND boot leaves it. The RAM test of #119 chose Pr1sme in
/// exactly that state: the menu believed the stale configuration and hung on its first GPMI
/// register access (the trail's last event GPMI_CTRL0 after step 19). Without the first stage
/// the menu touches no NAND register at all: Pr1sme gives error 0x90 and the USB loading mode.
static FROM_FIRST_STAGE: AtomicBool = AtomicBool::new(false);

/// The first stage's configuration block, as it left it: only if the first stage started this
/// menu ([`FROM_FIRST_STAGE`]) and not from a RAM-test configuration.
fn first_stage_config() -> Result<Config, config::ConfigError> {
    if !FROM_FIRST_STAGE.load(Ordering::Relaxed) {
        return Err(config::ConfigError::Magic);
    }
    let cfg = first_stage_config_in_ocram()?;
    if cfg.ram_test {
        return Err(config::ConfigError::Magic);
    }
    Ok(cfg)
}

/// The configuration block in the first stage's image in the on-chip RAM.
fn first_stage_config_in_ocram() -> Result<Config, config::ConfigError> {
    // SAFETY: the first stage's first page in the on-chip RAM (read only; nothing of the menu lives
    // there). A menu started on its own (a RAM test) finds no valid block: refused.
    let own: &[u8; DATA] = unsafe { &*(FIRST_STAGE as *const [u8; DATA]) };
    Config::decode(&own[config::OFFSET..config::OFFSET + config::LEN])
}

/// The loading screen's bar, redrawn when it moves by a pixel or more; and the load's timing.
struct Bar<'a> {
    fb: &'a mut [u32],
    last: u32,
    /// The load's ticks in all and of SHA-256 (`osimage::Progress::timing`).
    timing: (u32, u32),
}

impl osimage::Progress for Bar<'_> {
    fn step(&mut self, done: u32, total: u32) {
        let w = if total == 0 { 0 } else { done * menu::BAR_W as u32 / total.max(1) };
        if w != self.last || done == total {
            self.last = w;
            menu::render_progress(self.fb, done, total);
        }
    }
    fn now(&mut self) -> u32 {
        timer::ticks()
    }
    fn timing(&mut self, total: u32, hashing: u32) {
        self.timing = (total, hashing);
    }
}

/// The menu's clock: the CPU's cycle counter (PMCCNTR), counting every 64th cycle (a 32-bit count
/// lasts over ten minutes at 396 MHz). Only CP15 registers: no peripheral.
mod timer {
    use prisme_g2_loader::regs;
    use prisme_g2_loader::trail::{self, time};

    /// Starts the counter from 0 (PMCR: E, C (reset), D (every 64 cycles); PMCNTENSET bit 31).
    pub fn start() {
        // SAFETY: the performance monitor's control and enable registers (PL1): no effect on
        // memory or on any peripheral.
        unsafe {
            core::arch::asm!(
                "mcr p15, 0, {e}, c9, c12, 1",
                "mcr p15, 0, {c}, c9, c12, 0",
                "isb",
                e = in(reg) 1u32 << 31,
                c = in(reg) 0b1101u32,
                options(nostack)
            )
        };
    }

    /// The count (ticks of 64 cycles).
    pub fn ticks() -> u32 {
        let v: u32;
        // SAFETY: reads the cycle counter.
        unsafe { core::arch::asm!("mrc p15, 0, {}, c9, c13, 0", out(reg) v, options(nomem, nostack)) };
        v
    }

    /// The ARM clock in MHz as the CCM says (reads only).
    pub fn mhz() -> u32 {
        use crate::hw::r32;
        regs::arm_mhz(r32(regs::ANALOG_PLL_ARM), r32(regs::CCM_CCSR), r32(regs::CCM_CACRR))
    }

    /// The timing in the trail (`trail::time`): the clock, the load and its hashing, the menu's
    /// whole run, in milliseconds.
    pub fn record(load: (u32, u32)) {
        let mhz = mhz();
        crate::hw::mark(trail::time_event(time::ARM_MHZ, mhz));
        crate::hw::mark(trail::time_event(time::LOAD_MS, trail::ms_of(load.0, mhz)));
        crate::hw::mark(trail::time_event(time::HASH_MS, trail::ms_of(load.1, mhz)));
        crate::hw::mark(trail::time_event(time::MENU_MS, trail::ms_of(ticks(), mhz)));
    }
}

/// The NAND reader's page buffer on a cache line (64 bytes on the Cortex-A7): the DMA writes
/// `Reader::raw` (its first field), which the menu then invalidates line by line.
#[repr(C, align(64))]
struct LineReader(Reader);

/// The fast decoder's tables (`page::Fast`, 8 KiB in `.bss`), filled once for the code.
struct FastCell(core::cell::UnsafeCell<page::Fast>);
// SAFETY: one core, no interrupts (IRQ/FIQ masked): filled once by `fast_decoder`, read after.
unsafe impl Sync for FastCell {}
static FAST: FastCell = FastCell(core::cell::UnsafeCell::new(page::Fast::EMPTY));

/// The fast decoder for `bch`'s code (the menu loads Pr1sme once: filled once).
fn fast_decoder(bch: &prisme_g2_loader::bch::Bch) -> &'static page::Fast {
    // SAFETY: see `FastCell`: the only writer, before any reader (one load per run).
    unsafe {
        (*FAST.0.get()).fill(bch);
        &*FAST.0.get()
    }
}

/// Reads the region: the header, then every part into DRAM, each checked. U-Boot's entry, or the
/// breadcrumb's error code (`osimage::OsError::code`; 0x90 no configuration from the first stage,
/// 0x91 its layout unusable, 0x2x the NAND controller).
fn os_load(fb: &mut [u32]) -> Result<u32, u32> {
    let cfg = first_stage_config().map_err(|_| 0x90u32)?;
    let mut nand = platform::nand()?;
    let Some(r) = Reader::new(&cfg) else {
        platform::end(&mut nand);
        return Err(0x91);
    };
    let mut r = LineReader(r);
    let mut bar = Bar { fb, last: u32::MAX, timing: (0, 0) };
    let fast = fast_decoder(&r.0.bch);
    let res = osimage::find_header(&mut r.0, &mut nand)
        .and_then(|h| osimage::load_with(&h, &mut r.0, Some(fast), &mut nand, &mut hw::SocBus, &mut bar));
    platform::end(&mut nand);
    timer::record(bar.timing);
    res.map_err(osimage::OsError::code)
}

/// Whether Pr1sme owns the NAND (`osimage::installed`; `None`: not known).
fn pr1sme_installed() -> Option<bool> {
    let cfg = first_stage_config().ok()?;
    let mut nand = platform::nand().ok()?;
    let res = Reader::new(&cfg).and_then(|mut r| osimage::installed(&mut r, &mut nand));
    platform::end(&mut nand);
    res
}

/// The default with no key at RESET written in Pr1sme's header (`osimage::Header::default`), if a
/// valid header is found.
fn header_default() -> Option<u32> {
    let cfg = first_stage_config().ok()?;
    let mut nand = platform::nand().ok()?;
    let res = Reader::new(&cfg).and_then(|mut r| osimage::find_header(&mut r, &mut nand).ok().map(|h| h.default));
    platform::end(&mut nand);
    res
}

/// The first stage opened the menu because no key was held (its `--menu-on-reset` rule; the
/// breadcrumb's choice word says 6), not because 3 was held (choice 4: the menu, always).
fn no_key_at_reset() -> bool {
    hw::crumb_read(hw::crumb::CHOICE) & 0xff == NO_KEY_CHOICE
}

/// The first stage's choice word for "no key, the --menu-on-reset rule matched" (`main.rs`).
const NO_KEY_CHOICE: u32 = 6;

/// The menu's "Pr1sme": from the NAND region, else (nothing installed, or any failure) the USB
/// loading mode, the reason on the screen for a few seconds and in the breadcrumb. Never returns.
fn os_boot(fb: &mut [u32]) -> ! {
    hw::crumb_step(step::OS_LOAD);
    platform::log("P1LD: menu: Pr1sme from the NAND\n");
    menu::render_loading(fb);
    match os_load(fb) {
        Ok(entry) => {
            hw::crumb_step(step::OS_JUMP);
            platform::log("P1LD: menu: Pr1sme loaded and checked, starting U-Boot\n");
            // The hand-over U-Boot's board code looks for (osimage::UBOOT_HANDOVER).
            hw::crumb(hw::crumb::GPR10_AT_ENTRY, osimage::UBOOT_HANDOVER[0]);
            hw::crumb(hw::crumb::PREVIOUS, osimage::UBOOT_HANDOVER[1]);
            // U-Boot moves itself over the framebuffer: the screen off until Linux drives it.
            hw::display_release();
            hw::mark(entry);
            // SAFETY: U-Boot's image just loaded and checked (its SHA-256), its entry inside it
            // (osimage::Header::check).
            unsafe { menu_jump(entry) }
        }
        Err(code) => {
            hw::crumb(hw::crumb::ERROR, code);
            platform::log("P1LD: menu: Pr1sme not loaded from the NAND: USB loading mode\n");
            let mut why = *b"Pr1sme not loaded: error 0x00000000";
            for k in 0..8 {
                let d = ((code >> (4 * (7 - k))) & 0xf) as u8;
                why[27 + k] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
            }
            menu::render_failed(fb, core::str::from_utf8(&why).unwrap_or("Pr1sme not loaded"));
            hw::ms(if cfg!(feature = "qemu-test") { 10 } else { 4000 });
            hw::crumb_step(step::USB);
            hw::display_release();
            hw::usb_detach();
            hw::usb_mode()
        }
    }
}

#[no_mangle]
extern "C" fn menu_exception() -> ! {
    hw::crumb(hw::crumb::ERROR, 0xE1);
    hw::crumb_step(step::EXCEPTION);
    platform::log("P1LD: menu: CPU exception: USB loading mode\n");
    hw::display_release();
    hw::usb_detach();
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
    // Who started this menu (before the menu's own steps overwrite the breadcrumb).
    let entry_step = hw::crumb_read(hw::crumb::STEP);
    FROM_FIRST_STAGE.store(
        entry_step >> 16 == hw::crumb::MAGIC >> 16 && entry_step & 0xff == step::MENU_JUMP,
        Ordering::Relaxed,
    );
    timer::start();
    // V = 0: vectors at VBAR; then the flat map, the MMU and the caches on (mmu.rs).
    cpu::set_sctlr(cpu::sctlr() & !(1 << 13));
    mmu::on();
    // The display's registers as found, put back before every way out (hw::display_release).
    hw::display_save();
    // The first stage's flags (word 0 bits 8..15) kept in the menu's steps.
    hw::crumb_flags(hw::crumb_read(hw::crumb::STEP));
    hw::crumb_step(step::MENU_RUN);
    platform::log("P1LD: menu image running\n");
    let fb = hw::framebuffer();
    // No key at RESET and Pr1sme's header names it as the default: Pr1sme at once (3 held at RESET
    // always shows the menu; 2 held never gets here: the first stage's USB loading mode).
    if no_key_at_reset() && header_default() == Some(osimage::SLOT_PR1SME) {
        platform::log("P1LD: menu: no key, the default: Pr1sme\n");
        menu::render_loading(fb);
        hw::display_on();
        os_boot(fb)
    }
    let mut m = Menu::new();
    // Pr1sme owns the NAND: its entry highlighted (Enter starts it).
    if pr1sme_installed() == Some(true) {
        m.sel = 1;
    }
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
                    // HP OS's storage gone (Pr1sme owns the NAND), or not known: never HP's start
                    // (its storage layer would meet Pr1sme's blocks); say how to get HP back.
                    Entry::Hp if pr1sme_installed() != Some(false) => {
                        platform::log("P1LD: menu: HP OS refused: Pr1sme owns the NAND\n");
                        hw::crumb(hw::crumb::ERROR, 0x9F);
                        m.note = Some("HP OS is not on this calculator now: 3, then restore-hp.sh on the computer.");
                        menu::render(fb, &m);
                    }
                    Entry::Hp => {
                        platform::log("P1LD: menu: HP OS (HP once, warm reset)\n");
                        hw::crumb_step(step::HP_ONCE);
                        hw::display_release();
                        hw::hp_once_reset()
                    }
                    Entry::Pr1sme => os_boot(fb),
                    Entry::Usb => {
                        platform::log("P1LD: menu: USB loading mode\n");
                        hw::crumb_step(step::USB);
                        hw::display_release();
                        hw::usb_detach();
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

    use prisme_g2_loader::gpmi::Ahead;

    use crate::hw::{self, CachedHw};

    pub fn log(_: &str) {}
    pub fn keys() -> Matrix {
        crate::hw::keys_now().0
    }
    /// The NAND reader, as the first stage left the controller (it ran after the ROM's NAND boot),
    /// with one page read ahead (`gpmi::Ahead`: the load's next page on the bus while the CPU
    /// works on this one).
    pub fn nand() -> Result<Ahead<CachedHw>, u32> {
        hw::gpmi_begin_with(hw::CachedHw).map(Ahead::new)
    }
    /// No chain left running, then the controller put back.
    pub fn end(n: &mut Ahead<CachedHw>) {
        n.end()
    }
}

#[cfg(feature = "qemu-test")]
mod platform {
    pub use crate::qemu::{end, log, nand};
    pub fn keys() -> prisme_g2_loader::keys::Matrix {
        crate::qemu::keys().0
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    hw::crumb(hw::crumb::ERROR, 0xEF);
    hw::display_release();
    hw::usb_detach();
    hw::usb_mode()
}
