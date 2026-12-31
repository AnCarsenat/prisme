//! The loader's hardware, both stages' (the first stage `main.rs`, the boot menu `menu_main.rs`):
//! every register it writes goes through [`w32`] / [`w16`] and the [`Reg`] enum, whose addresses
//! are `prisme_g2_loader::regs` (the documented list), the breadcrumb included (`SRC_GPR3..8`);
//! the DCDs (HP's, and the menu image's: Pr1sme's DRAM set-up) through [`SocBus`] (only
//! [`dcd::allowed`] addresses) and the copy of an image through [`SocBus::copy_to`] (only DRAM).
//! `tools/g2/check` (`check_loader_source`) holds this file to that: `write_volatile` appears in
//! those functions only.
//!
//! The NAND reader's register protocol is `prisme_g2_loader::gpmi` (no access that can stall the
//! bus, host-tested against a simulated controller); this file maps its registers ([`Hw`]) and
//! keeps the trail (`prisme_g2_loader::trail`, the on-chip RAM, written only by [`trail_w`]).
//!
//! Untested on hardware: the KPP scan and the GPMI reads below are written from the i.MX6ULL
//! reference manual's register descriptions and Linux's drivers (`imx_keypad.c`,
//! `gpmi-nand`), not run on a G2 yet. The loader proves its NAND reader before trusting it
//! (`boot::self_test`: its own first page read back through it), and every wait is bounded.
//! (Phase 4a has since worked on the owner's G2.) Untested on hardware: the GPMI start-up (only
//! when the ROM left the GPMI off: a RAM test), and phase 4b's display code (the clocks, the
//! panel over its bus, the LCDIF, the backlight, power-off), which plays back
//! `prisme_g2_loader::display`'s values, those of Pr1sme's Linux on the G2.

use core::ptr::{read_volatile, write_volatile};

use prisme_g2_loader::boot::Memory;
use prisme_g2_loader::config::ResetSource;
use prisme_g2_loader::dcd::{self, Bus};
use prisme_g2_loader::display::{self, handover, lcdif, panel};
use prisme_g2_loader::image::{DRAM_END, DRAM_START};
use prisme_g2_loader::keys::{Matrix, COLS, ROWS};
use prisme_g2_loader::regs;
use prisme_g2_loader::trail;
use prisme_g2_loader::usb;

/// The registers the loader writes (addresses: `prisme_g2_loader::regs`).
#[derive(Clone, Copy)]
pub enum Reg {
    CcmCcgr5,
    /// Pad `i` of `regs::KPP_PADS`: its mux, pad control, input select.
    PadMux(usize),
    PadCtl(usize),
    PadDaisy(usize),
    KppKpcr,
    KppKddr,
    KppKpdr,
    GpmiCtrl0Clr,
    GpmiTiming0,
    GpmiTiming1,
    GpmiCtrl1Set,
    GpmiCtrl1Clr,
    GpmiEccctrlSet,
    GpmiEccctrlClr,
    /// The APBH-DMA, for the NAND reader (`prisme_g2_loader::gpmi`): channel 0's clock gate,
    /// completion and error bits, reset, next descriptor and semaphore.
    DmaGateClr,
    DmaIrqClr,
    DmaErrClr,
    DmaReset,
    DmaNext,
    DmaSema,
    SrcScr,
    /// Breadcrumb word `i` (`regs::CRUMB_GPRS`: SRC_GPR3..SRC_GPR8).
    Crumb(usize),
    // The GPMI start-up (only when the ROM left the GPMI off: a RAM test).
    CcmCcgr0,
    CcmCcgr4,
    CcmCs2cdr,
    GpmiCtrl0Set,
    BchCtrlSet,
    BchCtrlClr,
    ApbhCtrl0Set,
    ApbhCtrl0Clr,
    /// NAND pad `i`: its mux, its pad control.
    NandPadMux(usize),
    NandPadCtl(usize),
    SrcGpr9,
    SrcGpr10,
    Wdog1Wcr,
    // Phase 4b, the menu only (regs::MENU_WRITTEN).
    CcmCbcmr,
    CcmCscdr2,
    PllVideo,
    PllVideoClr,
    PllVideoNum,
    PllVideoDenom,
    Misc2Clr,
    Misc2Set,
    /// Pad `i` of `display::PADS`: its mux, its pad control.
    DisplayPadMux(usize),
    DisplayPadCtl(usize),
    PwmPadMux,
    PwmPadCtl,
    HsyncDaisy,
    Gpio2Dr,
    Gpio2Gdir,
    Gpio3Dr,
    Gpio3Gdir,
    Gpio4Dr,
    Gpio4Gdir,
    Pwm7Cr,
    Pwm7Sar,
    Pwm7Pr,
    /// An LCDIF register (offsets: `display::lcdif`).
    Lcdif(u32),
    SnvsLpcr,
    /// The menu's USB detach (`prisme_g2_loader::usb`).
    UsbOtg1Usbcmd,
    Usbphy1CtrlSet,
}

impl Reg {
    // Inlined: every write of a constant register becomes one store to a constant address (no
    // table of all the registers in the image).
    #[inline(always)]
    fn addr(self) -> usize {
        (match self {
            Reg::CcmCcgr5 => regs::CCM_CCGR5,
            Reg::PadMux(i) => regs::IOMUXC + regs::KPP_PADS[i].0,
            Reg::PadCtl(i) => regs::IOMUXC + regs::KPP_PADS[i].1,
            Reg::PadDaisy(i) => regs::IOMUXC + regs::KPP_PADS[i].2,
            Reg::KppKpcr => regs::KPP_KPCR,
            Reg::KppKddr => regs::KPP_KDDR,
            Reg::KppKpdr => regs::KPP_KPDR,
            Reg::GpmiCtrl0Clr => regs::GPMI_CTRL0_CLR,
            Reg::GpmiTiming0 => regs::GPMI_TIMING0,
            Reg::GpmiTiming1 => regs::GPMI_TIMING1,
            Reg::GpmiCtrl1Set => regs::GPMI_CTRL1_SET,
            Reg::GpmiCtrl1Clr => regs::GPMI_CTRL1_CLR,
            Reg::GpmiEccctrlSet => regs::GPMI_ECCCTRL_SET,
            Reg::GpmiEccctrlClr => regs::GPMI_ECCCTRL_CLR,
            Reg::DmaGateClr => regs::APBH_CTRL0_CLR,
            Reg::DmaIrqClr => regs::APBH_CTRL1_CLR,
            Reg::DmaErrClr => regs::APBH_CTRL2_CLR,
            Reg::DmaReset => regs::APBH_CHANNEL_CTRL_SET,
            Reg::DmaNext => regs::APBH_CH0_NXTCMDAR,
            Reg::DmaSema => regs::APBH_CH0_SEMA,
            Reg::SrcScr => regs::SRC_SCR,
            Reg::Crumb(i) => regs::CRUMB_GPRS[i],
            Reg::CcmCcgr0 => regs::CCM_CCGR0,
            Reg::CcmCcgr4 => regs::CCM_CCGR4,
            Reg::CcmCs2cdr => regs::CCM_CS2CDR,
            Reg::GpmiCtrl0Set => regs::GPMI_CTRL0_SET,
            Reg::BchCtrlSet => regs::BCH_CTRL_SET,
            Reg::BchCtrlClr => regs::BCH_CTRL_CLR,
            Reg::ApbhCtrl0Set => regs::APBH_CTRL0_SET,
            Reg::ApbhCtrl0Clr => regs::APBH_CTRL0_CLR,
            Reg::NandPadMux(i) => regs::IOMUXC + regs::NAND_PAD_MUX + 4 * (i as u32 & 15),
            Reg::NandPadCtl(i) => regs::IOMUXC + regs::NAND_PAD_CTL + 4 * (i as u32 & 15),
            Reg::SrcGpr9 => regs::SRC_GPR9,
            Reg::SrcGpr10 => regs::SRC_GPR10,
            Reg::Wdog1Wcr => regs::WDOG1_WCR,
            Reg::CcmCbcmr => regs::CCM_CBCMR,
            Reg::CcmCscdr2 => regs::CCM_CSCDR2,
            Reg::PllVideo => regs::ANALOG_PLL_VIDEO,
            Reg::PllVideoClr => regs::ANALOG_PLL_VIDEO_CLR,
            Reg::PllVideoNum => regs::ANALOG_PLL_VIDEO_NUM,
            Reg::PllVideoDenom => regs::ANALOG_PLL_VIDEO_DENOM,
            Reg::Misc2Clr => regs::ANALOG_MISC2_CLR,
            Reg::Misc2Set => regs::ANALOG_MISC2_SET,
            Reg::DisplayPadMux(i) => regs::IOMUXC + display::PADS[i].0,
            Reg::DisplayPadCtl(i) => regs::IOMUXC + display::PADS[i].1,
            Reg::PwmPadMux => regs::IOMUXC + display::PWM_PAD.0,
            Reg::PwmPadCtl => regs::IOMUXC + display::PWM_PAD.1,
            Reg::HsyncDaisy => regs::IOMUXC + display::HSYNC_DAISY,
            Reg::Gpio2Dr => regs::GPIO2_DR,
            Reg::Gpio2Gdir => regs::GPIO2_GDIR,
            Reg::Gpio3Dr => regs::GPIO3_DR,
            Reg::Gpio3Gdir => regs::GPIO3_GDIR,
            Reg::Gpio4Dr => regs::GPIO4_DR,
            Reg::Gpio4Gdir => regs::GPIO4_GDIR,
            Reg::Pwm7Cr => regs::PWM7_PWMCR,
            Reg::Pwm7Sar => regs::PWM7_PWMSAR,
            Reg::Pwm7Pr => regs::PWM7_PWMPR,
            Reg::Lcdif(off) => regs::LCDIF + (off & 0x3fc),
            Reg::SnvsLpcr => regs::SNVS_LPCR,
            Reg::UsbOtg1Usbcmd => regs::USB_OTG1_USBCMD,
            Reg::Usbphy1CtrlSet => regs::USBPHY1_CTRL_SET,
        }) as usize
    }
}

/// Writes a 32-bit register of the list.
#[inline(always)]
pub fn w32(r: Reg, v: u32) {
    // SAFETY: a documented i.MX6ULL register of the list (`Reg`); the loader runs alone.
    unsafe { write_volatile(r.addr() as *mut u32, v) }
}

/// Writes a 16-bit register of the list (KPP, WDOG).
#[inline(always)]
pub fn w16(r: Reg, v: u16) {
    // SAFETY: as `w32`.
    unsafe { write_volatile(r.addr() as *mut u16, v) }
}

/// Reads a 32-bit register (reads change nothing on the registers the loader reads).
#[inline(always)]
pub fn r32(addr: u32) -> u32 {
    // SAFETY: an aligned, documented register address.
    unsafe { read_volatile(addr as usize as *const u32) }
}

/// Reads a 16-bit register.
#[inline(always)]
pub fn r16(addr: u32) -> u16 {
    // SAFETY: as `r32`.
    unsafe { read_volatile(addr as usize as *const u16) }
}

/// A pause of about `n` loop turns (each at least a few cycles; the ARM core runs at 396 MHz
/// after the ROM, HARDWARE.md §1.3, so 1000 turns ≥ 2.5 µs).
#[inline(never)]
pub fn spin(n: u32) {
    for _ in 0..n {
        core::hint::spin_loop();
        // SAFETY: a no-op instruction; keeps the loop from being removed.
        unsafe { core::arch::asm!("nop", options(nomem, nostack)) };
    }
}

// --- The breadcrumb: why the loader did what it did ------------------------------------------------

/// The breadcrumb: six words in `SRC_GPR3..SRC_GPR8` (`regs::CRUMB_GPRS`), which survive a warm
/// reset and which neither the ROM nor U-Boot use on the i.MX6ULL. Read after a hang with
/// `tools/g2/install/read-crumbs.sh` (the pad short and RESET, then the ROM's serial downloader
/// reads them over USB), if RESET is a warm reset (H1); or after a RAM boot by `tools/g2/facts`.
/// The words and their evidence bits: `prisme_g2_loader::evidence` (decoded by
/// `tools/g2/install/crumbs.py`).
pub mod crumb {
    /// `"P1"` in bits 16..31 ([`MAGIC`]), the entry flags in bits 8..15
    /// (`evidence::entry`, `evidence::GPMI_*`), the step in bits 0..7 (`step`).
    pub const STEP: usize = 0;
    /// The choice made from the keys (1 HP, 2 HP after 1 is up, 3 USB, 4 menu, 6 menu by the
    /// `--menu-on-reset` rule) in bits 0..7; the key scan's summary above it (`keys_word`); the
    /// GPMI's clocks instead when the NAND reader failed (`evidence::clock_word`).
    pub const CHOICE: usize = 1;
    /// The last error code (below 0x100), or 0x100 | the block where the self-test found the
    /// loader (the NAND reader proven, no error since); with evidence above bit 8 when the reader
    /// failed.
    pub const ERROR: usize = 2;
    /// The keys seen (columns 4..7 of the matrix); `evidence::ivt_word` when the reader failed;
    /// in the RAM-test build after a CPU exception its return address.
    pub const KEYS: usize = 3;
    /// SRC_GPR10 at entry (bit 28: a boot-mode override, the USB loading mode's; bit 30: the
    /// ROM's secondary boot came back); `evidence::gpmi_word` when the reader failed; in the
    /// RAM-test build after a CPU exception the fault address (DFAR; for a prefetch abort not meaningful).
    pub const GPR10_AT_ENTRY: usize = 4;
    /// Zero (loaders up to #92 kept the previous start's record here, `evidence::previous`); in
    /// the RAM-test build `GPMI_DEBUG3` when a read stopped in the controller.
    pub const PREVIOUS: usize = 5;
    /// `"P1"`.
    pub const MAGIC: u32 = 0x5031 << 16;
}

/// The entry flags and the GPMI's state (word 0 bits 8..15), kept for every step.
static FLAGS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Adds flags to word 0 (bits 8..15).
pub fn crumb_flags(f: u32) {
    FLAGS.fetch_or(f & 0xff00, core::sync::atomic::Ordering::Relaxed);
}

/// Breadcrumb steps (both stages).
pub mod step {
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
    pub const MENU_JUMP: u32 = 15;
    /// The menu image (second stage) running, and its display on.
    pub const MENU_RUN: u32 = 16;
    pub const MENU_SHOWN: u32 = 17;
    /// 5 held: HP's image loaded, the jump not taken (USB loading mode instead).
    pub const DRY_RUN: u32 = 18;
    /// The menu's "Pr1sme": reading the NAND region (install-design §10).
    pub const OS_LOAD: u32 = 19;
    /// Every part loaded and checked: jumping to U-Boot.
    pub const OS_JUMP: u32 = 20;
}

/// Records one breadcrumb word.
pub fn crumb(word: usize, v: u32) {
    w32(Reg::Crumb(word), v);
}

/// The step, with the magic and the flags.
#[inline(never)]
pub fn crumb_step(step: u32) {
    let v = crumb::MAGIC | FLAGS.load(core::sync::atomic::Ordering::Relaxed) | step;
    mark(v);
    crumb(crumb::STEP, v);
}

/// A breadcrumb word as it is now (also as the previous start left it, before `crumbs_clear`).
pub fn crumb_read(word: usize) -> u32 {
    r32(regs::CRUMB_GPRS[word])
}

/// All six words to zero (at entry the caller then sets word 5, the previous start's record).
pub fn crumbs_clear() {
    for w in 0..regs::CRUMB_GPRS.len() {
        crumb(w, 0);
    }
}

// --- The trail: where a start stopped, in the on-chip RAM (`prisme_g2_loader::trail`) ---------------

/// Writes one word of the trail's memory, only inside `trail::BASE..trail::END` (above the first
/// stage's stack, below the ROM's data at 0x00910000): the loader's only write to the on-chip RAM
/// outside its own image, `.bss` and stack.
#[inline(never)]
pub fn trail_w(addr: u32, v: u32) {
    if !(trail::BASE..trail::END).contains(&addr) || !addr.is_multiple_of(4) {
        return;
    }
    // SAFETY: a word of the trail's memory (checked above), used by nothing else.
    unsafe { write_volatile(addr as usize as *mut u32, v) }
}

/// One event of the trail: what the loader is about to access, or its step
/// (`prisme_g2_loader::trail`); the same event twice in a row once.
#[inline(never)]
pub fn mark(v: u32) {
    let n = r32(trail::COUNT);
    if n != 0 && r32(trail::slot(n - 1)) == v {
        return;
    }
    trail_w(trail::slot(n), v);
    trail_w(trail::COUNT, n + 1);
}

/// Called by `_start` right after the swap fix, before `.bss` is zeroed (it uses no static): the
/// trail begun, its first event the entry ([`entry_event`]), so that a start which stops anywhere
/// after the ROM's hand-over leaves a mark (install-design §9.10).
#[no_mangle]
extern "C" fn p1ld_trail_start() {
    trail_begin();
    mark(trail::entry_event(r32(regs::SRC_SRSR), r32(regs::SRC_GPR10), mmdc_live()));
}

/// At entry (from `_start`): the previous start's trail (if it holds the magic) copied to
/// `trail::PREV`, then a new, empty trail.
fn trail_begin() {
    if r32(trail::BASE) == trail::MAGIC {
        for k in 0..trail::WORDS as u32 {
            trail_w(trail::PREV + 4 * k, r32(trail::BASE + 4 * k));
        }
    }
    for k in 1..4 {
        trail_w(trail::BASE + 4 * k, 0);
    }
    trail_w(trail::BASE, trail::MAGIC);
}

/// 2 + RESET, before the USB loading mode: the previous start's trail, if it holds the magic, in
/// the breadcrumb's words 3..5 (`trail::summary`: its last two events, its count and the page's
/// progress), and the copy marked shown (so a later start does not show it again).
pub fn trail_report() {
    let p = |k: u32| r32(trail::PREV + 4 * k);
    if p(0) != trail::MAGIC {
        return;
    }
    let n = p(1);
    crumb(crumb::KEYS, p(trail::back_word(n, 0)));
    crumb(crumb::GPR10_AT_ENTRY, p(trail::back_word(n, 1)));
    crumb(crumb::PREVIOUS, trail::summary_word(n, p(2)));
    trail_w(trail::PREV, trail::SHOWN);
}

// --- KPP: the keypad -----------------------------------------------------------------------------

/// Everything the scan changes, to put back.
struct KppSaved {
    ccgr5: u32,
    pads: [(u32, u32, u32); 15],
    kpcr: u16,
    kddr: u16,
    kpdr: u16,
}

fn kpp_on() -> KppSaved {
    let mut s = KppSaved { ccgr5: r32(regs::CCM_CCGR5), pads: [(0, 0, 0); 15], kpcr: 0, kddr: 0, kpdr: 0 };
    w32(Reg::CcmCcgr5, s.ccgr5 | (3 << 8));
    for (i, p) in regs::KPP_PADS.iter().enumerate() {
        let daisy = if p.2 != 0 { r32(regs::IOMUXC + p.2) } else { 0 };
        s.pads[i] = (r32(regs::IOMUXC + p.0), r32(regs::IOMUXC + p.1), daisy);
        w32(Reg::PadCtl(i), p.3);
        if p.2 != 0 {
            w32(Reg::PadDaisy(i), 0);
        }
        w32(Reg::PadMux(i), regs::KPP_MUX_MODE);
    }
    s.kpcr = r16(regs::KPP_KPCR);
    s.kddr = r16(regs::KPP_KDDR);
    s.kpdr = r16(regs::KPP_KPDR);
    // Linux imx_keypad_config(): rows enabled, columns open drain, columns driven 0, columns
    // outputs and rows inputs.
    w16(Reg::KppKpcr, u16::from(ROWS) | (u16::from(COLS) << 8));
    w16(Reg::KppKpdr, s.kpdr & 0x00ff);
    w16(Reg::KppKddr, 0xff00);
    s
}

fn kpp_off(s: &KppSaved) {
    w16(Reg::KppKddr, s.kddr);
    w16(Reg::KppKpdr, s.kpdr);
    w16(Reg::KppKpcr, s.kpcr);
    for (i, p) in regs::KPP_PADS.iter().enumerate() {
        w32(Reg::PadMux(i), s.pads[i].0);
        w32(Reg::PadCtl(i), s.pads[i].1);
        if p.2 != 0 {
            w32(Reg::PadDaisy(i), s.pads[i].2);
        }
    }
    w32(Reg::CcmCcgr5, s.ccgr5);
}

/// One scan (Linux `imx_keypad_scan_matrix`): per column, the rows that read low. The waits are
/// generous whatever the core's clock (the ROM's NAND boot may leave it faster than its serial
/// downloader does, and each loop turn may take a single cycle with the instruction cache on):
/// 10 000 turns ≥ 10 µs at 1 GHz, five times Linux's discharge and twice its sample delay.
fn kpp_scan() -> Matrix {
    let mut m = [0u8; 8];
    for (col, out) in m.iter_mut().enumerate() {
        if COLS & (1 << col) == 0 {
            continue;
        }
        // Discharge: columns high, push-pull, then open drain again.
        w16(Reg::KppKpdr, r16(regs::KPP_KPDR) | 0xff00);
        w16(Reg::KppKpcr, r16(regs::KPP_KPCR) & !(u16::from(COLS) << 8));
        spin(10_000);
        w16(Reg::KppKpcr, r16(regs::KPP_KPCR) | (u16::from(COLS) << 8));
        // This column low, the others high; sample the rows.
        w16(Reg::KppKpdr, r16(regs::KPP_KPDR) & !(1 << (8 + col)));
        spin(20_000);
        *out = !(r16(regs::KPP_KPDR) as u8) & ROWS;
    }
    // Standby: columns 0.
    w16(Reg::KppKpdr, r16(regs::KPP_KPDR) & 0x00ff);
    m
}

/// The keys held now: a debounced matrix (three identical scans), or all up if the matrix never
/// settles in 60 scans (~0.1 s or more); and the scan's summary for the breadcrumb
/// ([`keys_word`]'s bits 12..31: the scans taken, 15 = never settled; the rows seen down in
/// columns 6 and 7 in any scan). The KPP, its pads and its clock are put back as found.
pub fn keys_now() -> (Matrix, u32) {
    let s = kpp_on();
    spin(400_000); // the pull-ups settle (≥ 0.4 ms)
    let mut d = prisme_g2_loader::keys::Debounce::default();
    let mut got = [0u8; 8];
    let mut seen = [0u8; 8];
    let mut n = 15;
    for k in 0..60 {
        let m = kpp_scan();
        for (a, b) in seen.iter_mut().zip(m) {
            *a |= b;
        }
        if let Some(m) = d.push(m) {
            got = m;
            n = (k + 1).min(14);
            break;
        }
        spin(10_000);
    }
    kpp_off(&s);
    (got, (n << 12) | (u32::from(seen[6]) << 16) | (u32::from(seen[7]) << 24))
}

/// Word 1 (CHOICE): the choice, the keys down (bits 11..8, at most 15) and the scan's summary
/// ([`keys_now`]).
pub fn keys_word(choice: u32, m: &Matrix, scan: u32) -> u32 {
    choice | (prisme_g2_loader::keys::count(m).min(15) << 8) | scan
}

// --- GPMI: raw page reads (the reader: `prisme_g2_loader::gpmi`) ------------------------------------

use prisme_g2_loader::gpmi::{self as reader, Regs, TIMEOUT, W};
#[cfg(feature = "ramtest")]
use prisme_g2_loader::gpmi::{CLKGATE, CTRL1_DEV_RESET, SFTRST};

/// The GPMI's registers for the reader (`prisme_g2_loader::gpmi`, which never makes an access
/// that can stall the bus; install-design §9.9), each access it is about to make marked in the
/// trail.
pub struct Hw;

impl Regs for Hw {
    fn rd(&mut self, addr: u32) -> u32 {
        r32(addr)
    }

    fn wr(&mut self, w: W, v: u32) {
        mark(w.addr());
        match w {
            W::Ctrl1Set => w32(Reg::GpmiCtrl1Set, v),
            W::Ctrl1Clr => w32(Reg::GpmiCtrl1Clr, v),
            W::EccctrlSet => w32(Reg::GpmiEccctrlSet, v),
            W::EccctrlClr => w32(Reg::GpmiEccctrlClr, v),
            W::DmaGateClr => w32(Reg::DmaGateClr, v & reader::CH0),
            W::DmaIrqClr => w32(Reg::DmaIrqClr, v),
            W::DmaErrClr => w32(Reg::DmaErrClr, v),
            W::DmaReset => w32(Reg::DmaReset, v & reader::CH0_RESET),
            W::DmaNext => w32(Reg::DmaNext, v),
            W::DmaSema => w32(Reg::DmaSema, v),
        }
    }

    fn barrier(&mut self) {
        // SAFETY: a barrier (the descriptors in memory before the DMA starts, its writes after).
        unsafe { core::arch::asm!("dsb", options(nostack)) };
    }

    fn mark(&mut self, v: u32) {
        mark(v);
    }

    fn seen(&mut self, v: u32) {
        trail_w(trail::SEEN, v);
    }

    fn progress(&mut self, bytes: u32) {
        trail_w(trail::PROGRESS, bytes);
    }
}

/// The NAND reader.
pub type Gpmi = reader::Gpmi<Hw>;

/// [`Hw`] for the boot menu, which runs with its data cache on (`mmu.rs`): the same registers,
/// and the DMA's memory kept coherent (the chain and command bytes cleaned before the DMA reads
/// them; the page's buffer cleaned and invalidated before, invalidated after).
pub struct CachedHw;

impl Regs for CachedHw {
    fn rd(&mut self, addr: u32) -> u32 {
        Hw.rd(addr)
    }
    fn wr(&mut self, w: W, v: u32) {
        Hw.wr(w, v)
    }
    fn barrier(&mut self) {
        Hw.barrier()
    }
    fn dma_reads(&mut self, p: *const u8, len: usize) {
        crate::cpu::clean_dcache(p as u32, len as u32);
    }
    fn dma_writes(&mut self, p: *const u8, len: usize, after: bool) {
        if after {
            crate::cpu::invalidate_dcache(p as u32, len as u32);
        } else {
            crate::cpu::clean_invalidate_dcache(p as u32, len as u32);
        }
    }
    fn mark(&mut self, v: u32) {
        mark(v);
    }
    fn seen(&mut self, v: u32) {
        Hw.seen(v)
    }
    fn progress(&mut self, bytes: u32) {
        Hw.progress(bytes)
    }
}

/// The boot menu's NAND reader.
pub type CachedGpmi = reader::Gpmi<CachedHw>;

/// Whether the GPMI's clocks and its bus's (APBH) are on: only then are its registers read.
fn gpmi_clocked() -> bool {
    reader::clocked(&mut Hw)
}

/// The blocks [`stmp_reset`] resets (the RAM-test start-up).
#[cfg(feature = "ramtest")]
#[derive(Clone, Copy)]
enum Block {
    Gpmi,
    Bch,
    Apbh,
}

/// The mxs block reset (U-Boot `mxs_reset_block`, Linux `gpmi_reset_block` / `stmp_reset_block`)
/// of the GPMI, the BCH engine or the APBH-DMA: SFTRST cleared, CLKGATE cleared; SFTRST set, which
/// gates the clock once the block has reset (CLKGATE set: this needs the block's clock running);
/// then both cleared again. `Err`: the breadcrumb's code of the step that never completed (0x22
/// SFTRST stuck, 0x23 CLKGATE never set: the block's clock does not run, 0x24 not out of reset).
#[cfg(feature = "ramtest")]
#[inline(never)]
fn stmp_reset(block: Block) -> Result<(), u32> {
    let (ctrl, set, clr) = match block {
        Block::Bch => (regs::BCH_CTRL, Reg::BchCtrlSet, Reg::BchCtrlClr),
        Block::Apbh => (regs::APBH_CTRL0, Reg::ApbhCtrl0Set, Reg::ApbhCtrl0Clr),
        Block::Gpmi => (regs::GPMI_CTRL0, Reg::GpmiCtrl0Set, Reg::GpmiCtrl0Clr),
    };
    let wait = |mask: u32, want: u32| (0..TIMEOUT).any(|_| r32(ctrl) & mask == want);
    w32(clr, SFTRST);
    if !wait(SFTRST, 0) {
        return Err(0x22);
    }
    w32(clr, CLKGATE);
    w32(set, SFTRST);
    spin(1000);
    if !wait(CLKGATE, CLKGATE) {
        return Err(0x23);
    }
    w32(clr, SFTRST);
    w32(clr, CLKGATE);
    if !wait(SFTRST | CLKGATE, 0) {
        return Err(0x24);
    }
    Ok(())
}

/// The GPMI start-up, for a loader the ROM did not start from NAND (a RAM test,
/// `tools/g2/install/try-loader.sh`), as Linux (`gpmi-nand`, `mxs-dma`, `clk-imx6ul.c`) starts
/// this controller on the backup kit, which read this NAND, and as close as known to what the
/// ROM's NAND boot leaves (`regs::ROM_GPMI_*`, recorded by 4 + RESET; the reasoned defaults
/// until then): the ENFC clock (the GPMI's I/O clock: `regs::RAMTEST_ENFC`, 22 MHz from PLL2
/// PFD2 by default) set with the GPMI's clocks gated (ERR007177); every GPMI, BCH and APBH clock
/// on; the NAND pads to the GPMI (the backup kit's settings); the APBH-DMA's block reset and its
/// burst bits (Linux `mxs_dma_init`: after a power-on it is held in reset, after the ROM's NAND
/// boot it is not, install-design §9.5), the GPMI's and the BCH's block resets; CTRL1 =
/// `regs::RAMTEST_CTRL1` (Linux's bits by default), the timing (`regs::RAMTEST_TIMING0/1`; TIMING2,
/// the synchronous modes', stays at its reset value as Linux leaves it). The write-protect pin stays asserted (DEV_RESET clear). Never
/// after the ROM's NAND boot (the controller is running then). The clock gates of the three blocks are read back on before any of them is touched (`regs::GPMI_BLOCKS`; RAM test 3,
/// install-design §9.7: #96 wrote the APBH-DMA at a wrong address). `Err`: the breadcrumb's code
/// 0x22..0x27, 0x29 (the APBH-DMA's reset), 0x2A (a gate did not read back on).
#[cfg(feature = "ramtest")]
#[inline(never)] // (its own symbol: crumbs.py --elf names an exception in it)
fn gpmi_start() -> Result<(), u32> {
    if r32(regs::ANALOG_PLL_SYS) & regs::PLL_LOCK == 0 || r32(regs::ANALOG_PFD_528) & regs::PFD2_CLKGATE != 0 {
        return Err(0x26);
    }
    w32(Reg::CcmCcgr4, r32(regs::CCM_CCGR4) & !regs::CCGR4_GPMI);
    w32(Reg::CcmCs2cdr, (r32(regs::CCM_CS2CDR) & !regs::CS2CDR_ENFC_MASK) | regs::RAMTEST_ENFC);
    w32(Reg::CcmCcgr0, r32(regs::CCM_CCGR0) | regs::CCGR0_APBHDMA);
    w32(Reg::CcmCcgr4, r32(regs::CCM_CCGR4) | regs::CCGR4_GPMI);
    // Every gate the three blocks need (regs::GPMI_BLOCKS) read back on before any is touched
    // (the two masks are disjoint: one test).
    if (!r32(regs::CCM_CCGR0) & regs::CCGR0_APBHDMA) | (!r32(regs::CCM_CCGR4) & regs::CCGR4_GPMI) != 0 {
        return Err(0x2a);
    }
    for i in 0..regs::NAND_PADS {
        let v = if i == regs::NAND_PAD_READY { regs::NAND_PAD_VALUE_READY } else { regs::NAND_PAD_VALUE };
        w32(Reg::NandPadCtl(i), v);
        w32(Reg::NandPadMux(i), 0);
    }
    stmp_reset(Block::Apbh).map_err(|_| 0x29u32)?;
    w32(Reg::ApbhCtrl0Set, regs::APBH_BURST);
    stmp_reset(Block::Gpmi)?;
    stmp_reset(Block::Bch).map_err(|_| 0x25u32)?;
    w32(Reg::GpmiCtrl1Clr, !0);
    w32(Reg::GpmiCtrl1Set, regs::RAMTEST_CTRL1 & !CTRL1_DEV_RESET);
    w32(Reg::GpmiTiming0, regs::RAMTEST_TIMING0);
    w32(Reg::GpmiTiming1, regs::RAMTEST_TIMING1);
    // (The gates were read back above and the GPMI's reset ended out of reset: 0x24.)
    if r32(regs::CCM_CS2CDR) & regs::CS2CDR_ENFC_MASK != regs::RAMTEST_ENFC {
        return Err(0x27);
    }
    Ok(())
}

/// The RAM-test build's evidence of a read that stopped in the controller: `GPMI_DEBUG2` (the
/// main and pin state machines, the BCH data handshake) and `GPMI_DEBUG3` (the device and APB
/// word counters). Only if the GPMI is still clocked.
#[cfg(feature = "ramtest")]
pub fn gpmi_debug() -> (u32, u32) {
    if !gpmi_clocked() {
        return (0, 0);
    }
    mark(regs::GPMI_DEBUG2);
    (r32(regs::GPMI_DEBUG2), r32(regs::GPMI_DEBUG3))
}

/// The evidence of the GPMI and its clocks (the breadcrumb's words 1 and 4, `prisme_g2_loader::
/// evidence`), after the NAND reader failed: the clocks always (the CCM is always readable), the
/// GPMI's registers only if its clocks are on.
pub fn gpmi_evidence(stat: u32) {
    let clocks =
        prisme_g2_loader::evidence::clock_word(r32(regs::CCM_CS2CDR), r32(regs::CCM_CCGR4), r32(regs::ANALOG_PFD_528));
    crumb(crumb::CHOICE, (crumb_read(crumb::CHOICE) & 0xff) | (clocks << 8));
    let g = if gpmi_clocked() {
        prisme_g2_loader::evidence::gpmi_word(r32(regs::GPMI_CTRL0), r32(regs::GPMI_CTRL1), stat)
    } else {
        0
    };
    crumb(crumb::GPR10_AT_ENTRY, g);
}

/// The NAND reader, if the controller is usable. After the ROM's NAND boot it is running and
/// nothing is changed but the two bits [`reader::Gpmi::end`] puts back; otherwise (the loader came
/// over USB: a RAM test) [`gpmi_start`] first. The state found is recorded in the breadcrumb's
/// flags (`evidence::GPMI_*`); `Err`: the breadcrumb's code (0x20, 0x22..0x2A).
pub fn gpmi_begin() -> Result<Gpmi, u32> {
    gpmi_begin_with(Hw)
}

/// [`gpmi_begin`] with the registers `regs` (the menu's [`CachedHw`]).
#[inline(always)]
pub fn gpmi_begin_with<R: Regs>(regs: R) -> Result<reader::Gpmi<R>, u32> {
    use prisme_g2_loader::evidence::{GPMI_CLOCKED, GPMI_IN_RESET};
    let clocked = gpmi_clocked();
    if clocked {
        crumb_flags(GPMI_CLOCKED);
    }
    if !reader::running(&mut Hw) {
        if clocked {
            crumb_flags(GPMI_IN_RESET);
        }
        // Only the RAM-test build has the start-up: the production build runs only after the
        // ROM's NAND boot, which leaves the controller running (as 4a: not usable otherwise).
        #[cfg(not(feature = "ramtest"))]
        return Err(0x20);
        #[cfg(feature = "ramtest")]
        {
            crumb_flags(prisme_g2_loader::evidence::GPMI_STARTED);
            gpmi_start()?;
        }
    }
    reader::Gpmi::open(regs)
}

// --- HP's DCD and image: the SoC bus, limited --------------------------------------------------------

/// The bus HP's DCD and image copy go through: DCD accesses only at [`dcd::allowed`]
/// addresses (checked again here), the copy only inside DRAM.
pub struct SocBus;

impl Bus for SocBus {
    fn read(&mut self, addr: u32, width: u8) -> u32 {
        if !dcd::allowed(addr, width) {
            return 0;
        }
        mark(addr);
        // SAFETY: an allowed DCD address (a register of CCM, IOMUXC, MMDC, or DRAM), aligned.
        unsafe {
            match width {
                1 => u32::from(read_volatile(addr as usize as *const u8)),
                2 => u32::from(read_volatile(addr as usize as *const u16)),
                _ => read_volatile(addr as usize as *const u32),
            }
        }
    }

    fn write(&mut self, addr: u32, width: u8, value: u32) {
        dcd_write(addr, width, value);
    }

    fn poll_delay(&mut self) {
        spin(10);
    }
}

/// One DCD write, at an allowed address only.
#[inline(never)]
fn dcd_write(addr: u32, width: u8, value: u32) {
    if !dcd::allowed(addr, width) {
        return;
    }
    mark(addr);
    // SAFETY: an allowed DCD address, aligned to its width (dcd::allowed).
    unsafe {
        match width {
            1 => write_volatile(addr as usize as *mut u8, value as u8),
            2 => write_volatile(addr as usize as *mut u16, value as u16),
            _ => write_volatile(addr as usize as *mut u32, value),
        }
    }
}

impl Memory for SocBus {
    fn copy_to(&mut self, addr: u32, data: &[u8]) {
        dram_copy(addr, data);
    }
}

/// Copies into DRAM only (the image plan was checked to lie in DRAM; checked again here).
#[inline(never)]
fn dram_copy(addr: u32, data: &[u8]) {
    if addr < DRAM_START || u64::from(addr) + data.len() as u64 > DRAM_END {
        return;
    }
    mark(addr);
    for (i, b) in data.iter().enumerate() {
        // SAFETY: inside DRAM (checked above), set up by HP's DCD just before.
        unsafe { write_volatile((addr as usize + i) as *mut u8, *b) }
    }
}

// --- Resets: the ROM's USB loading mode, the ROM's secondary boot ---------------------------------

/// SRC_GPR10's persistent secondary-boot bit at entry; cleared if set (the ROM came back to
/// the loader: it must not be asked again, or the calculator would reset forever).
pub fn take_secondary_flag() -> bool {
    let v = r32(regs::SRC_GPR10);
    crumb(crumb::GPR10_AT_ENTRY, v);
    if v & regs::GPR10_PERSIST_SECONDARY != 0 {
        w32(Reg::SrcGpr10, v & !regs::GPR10_PERSIST_SECONDARY);
        true
    } else {
        false
    }
}

/// The menu's "HP OS": the "HP once" marker in `SRC_GPR9` (`SRC_GPR10` bits 28 and 30 clear, so
/// the ROM ignores GPR9 and boots the NAND as at power-on), then the watchdog's **warm** reset, as
/// every reset of the loader's: the cold one (`SRC_SCR` warm_rst_enable cleared) did not restart
/// the owner's G2 (install-design §9.10: Linux's restart, which is cold, left it hung with the
/// screen as it was). HP's own restarts are warm too (the SCR's reset value), so HP's DCD runs
/// over a DRAM controller already set up whenever HP restarts itself.
pub fn hp_once_reset() -> ! {
    w32(Reg::SrcGpr9, regs::HP_ONCE);
    w32(Reg::SrcGpr10, r32(regs::SRC_GPR10) & !(regs::GPR10_BMODE | regs::GPR10_PERSIST_SECONDARY));
    wdog_reset()
}

/// Whether the DRAM controller is set up (`MMDC_MDCTL` SDE_0; read only, and only with its clock
/// on): the chip came from a warm reset after HP, Pr1sme or a DCD ran (Linux's `reboot`), not from
/// a power-on reset. Recorded in the trail's entry event only.
pub fn mmdc_live() -> bool {
    // (QEMU models no MMDC: the test's stand-in.)
    if cfg!(feature = "qemu-test") {
        return platform_mmdc_live();
    }
    r32(regs::CCM_CCGR3) & regs::CCGR3_MMDC_IPG != 0 && {
        mark(regs::MMDC_MDCTL);
        r32(regs::MMDC_MDCTL) & regs::MDCTL_SDE0 != 0
    }
}

#[cfg(feature = "qemu-test")]
fn platform_mmdc_live() -> bool {
    crate::qemu::mmdc_live()
}
#[cfg(not(feature = "qemu-test"))]
fn platform_mmdc_live() -> bool {
    false
}

/// The "HP once" marker at entry (the menu chose HP before this reset): cleared if set.
pub fn take_hp_once() -> bool {
    if r32(regs::SRC_GPR9) == regs::HP_ONCE && r32(regs::SRC_GPR10) & regs::GPR10_BMODE == 0 {
        w32(Reg::SrcGpr9, 0);
        true
    } else {
        false
    }
}

/// `--menu-on-reset`: the rule's register, read (never written).
pub fn reset_reading(src: ResetSource) -> u32 {
    r32(match src {
        ResetSource::SrcSrsr => regs::SRC_SRSR,
        ResetSource::SnvsHpsr => regs::SNVS_HPSR,
        ResetSource::SnvsLpsr => regs::SNVS_LPSR,
    })
}

/// The watchdog's reset now, warm (`SRC_SCR` warm_rst_enable set: SRC_GPR3..10 kept; the only
/// kind of reset the loader makes, install-design §9.10).
#[inline(never)]
fn wdog_reset() -> ! {
    w32(Reg::SrcScr, r32(regs::SRC_SCR) | regs::SCR_WARM_RESET);
    loop {
        w16(Reg::Wdog1Wcr, regs::WCR_RESET_NOW);
        spin(100_000);
    }
}

/// The ROM's serial downloader (USB 15a2:0080) after a warm reset: `SRC_GPR9 = 0x20`,
/// `SRC_GPR10 |= bit 28` (as `pr1sme-reboot-usb` and U-Boot's `bmode usb`).
pub fn usb_mode() -> ! {
    w32(Reg::SrcGpr9, regs::GPR9_SERIAL_DOWNLOADER);
    w32(Reg::SrcGpr10, (r32(regs::SRC_GPR10) & !regs::GPR10_PERSIST_SECONDARY) | regs::GPR10_BMODE);
    wdog_reset()
}

/// The menu's USB port (`prisme_g2_loader::usb`): its two registers, written only here.
struct UsbPort;

impl usb::Hw for UsbPort {
    fn rd(&mut self, addr: u32) -> u32 {
        r32(addr)
    }
    fn wr(&mut self, w: usb::W, v: u32) {
        match w {
            usb::W::Usbcmd => w32(Reg::UsbOtg1Usbcmd, v),
            usb::W::PhyCtrlSet => w32(Reg::Usbphy1CtrlSet, v),
        }
    }
    fn ms(&mut self, n: u32) {
        ms(n);
    }
}

/// The menu's USB port before its USB loading mode (`prisme_g2_loader::usb::detach`): if the
/// ROM's serial downloader left it running (the menu came over USB), the device detached from the
/// computer for a while, then the controller and its PHY in their reset state. Nothing if the
/// port never ran.
pub fn usb_detach() {
    let _ = usb::detach(&mut UsbPort);
}

/// The ROM's own secondary boot after a warm reset: `SRC_GPR10 |= bit 30` (U-Boot `bmode
/// secondary`), `SRC_GPR9` cleared; the ROM boots Firmware 2 of the FCB, HP's firmware 1, with its
/// own NAND driver. (Never with the DRAM controller still set up: `start_hp` does a cold reset
/// first, install-design §9.9.)
pub fn secondary_boot() -> ! {
    // (GPR9 as at power-on: a serial downloader's 0x20 left by an earlier USB loading mode, or
    // anything else, is not HP's to see; install-design §9.9.)
    w32(Reg::SrcGpr9, 0);
    w32(Reg::SrcGpr10, (r32(regs::SRC_GPR10) & !regs::GPR10_BMODE) | regs::GPR10_PERSIST_SECONDARY);
    wdog_reset()
}

// --- Phase 4b: DRAM, the display, power-off (the menu only) ----------------------------------------

/// The framebuffer in DRAM (set up by the menu image's DCD, Pr1sme's DRAM set-up).
pub fn framebuffer() -> &'static mut [u32] {
    const _: () = assert!(
        display::FB >= DRAM_START
            && display::FB as u64 + display::FB_BYTES as u64 <= DRAM_END
            && display::FB.is_multiple_of(64)
    );
    // SAFETY: 300 KiB of DRAM (checked above at build time), set up by the menu image's DCD, used by
    // nothing else while the menu runs.
    unsafe { core::slice::from_raw_parts_mut(display::FB as usize as *mut u32, display::WIDTH * display::HEIGHT) }
}

/// A pause of at least `n` milliseconds.
pub fn ms(n: u32) {
    for _ in 0..n {
        spin(400_000);
    }
}

/// One GPIO line: its data register (read-modify-write of the bit).
fn gpio_out(dr: Reg, dr_addr: u32, bit: u32, high: bool) {
    let v = r32(dr_addr);
    w32(dr, if high { v | (1 << bit) } else { v & !(1 << bit) });
}

/// The panel's bus on GPIO4 (SCK 21, CS 22 active low, MOSI 23): the only way to the panel is
/// `display::panel::write`, which refuses every register outside the allow-list.
struct PanelBus;

impl panel::Pins for PanelBus {
    fn sck(&mut self, high: bool) {
        gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_SCK.1, high);
    }
    fn select(&mut self, on: bool) {
        gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_CS.1, !on);
    }
    fn mosi(&mut self, high: bool) {
        gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_MOSI.1, high);
    }
    fn half_period(&mut self) {
        spin(4000); // ≥ 10 µs: well under 100 kHz
    }
}

/// Plays a panel sequence (`display::panel::PREPARE`, `ENABLE`, `DISABLE`).
fn panel_run(seq: &[panel::Step]) {
    for s in seq {
        match *s {
            panel::Step::ResetAssert => gpio_out(Reg::Gpio3Dr, regs::GPIO3_DR, display::gpio::PANEL_RESET.1, false),
            panel::Step::ResetRelease => gpio_out(Reg::Gpio3Dr, regs::GPIO3_DR, display::gpio::PANEL_RESET.1, true),
            panel::Step::WaitMs(n) => ms(n),
            panel::Step::Write(reg, value) => {
                let _ = panel::write(&mut PanelBus, reg, value);
            }
        }
    }
}

/// Polls an LCDIF register until `bit` is clear (bounded).
fn lcdif_wait_clear(off: u32, bit: u32) -> bool {
    (0..TIMEOUT).any(|_| r32(lcdif::BASE + off) & bit == 0)
}

/// The display on, showing the framebuffer: pads, GPIO lines, the 18 MHz pixel clock, the panel
/// (reset and set-up), the LCDIF in 8-bit serial RGB, the panel on, the backlight on. The order
/// of Linux's display start (panel prepare, controller, panel enable, backlight).
pub fn display_on() {
    DISPLAY_ON.store(true, core::sync::atomic::Ordering::Relaxed);
    // Pads, as the device tree.
    for (i, p) in display::PADS.iter().enumerate() {
        w32(Reg::DisplayPadCtl(i), p.3);
        w32(Reg::DisplayPadMux(i), p.2);
    }
    w32(Reg::HsyncDaisy, 0);
    // GPIO lines: SCK high (idle), CS high (not selected), MOSI low, panel reset released,
    // backlight off; then outputs.
    gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_SCK.1, true);
    gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_CS.1, true);
    gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_MOSI.1, false);
    gpio_out(Reg::Gpio3Dr, regs::GPIO3_DR, display::gpio::PANEL_RESET.1, true);
    gpio_out(Reg::Gpio2Dr, regs::GPIO2_DR, display::gpio::BACKLIGHT_EN.1, false);
    w32(Reg::Gpio4Gdir, r32(regs::GPIO4_GDIR) | (7 << 21));
    w32(Reg::Gpio3Gdir, r32(regs::GPIO3_GDIR) | (1 << 4));
    w32(Reg::Gpio2Gdir, r32(regs::GPIO2_GDIR) | (1 << 21));
    // The pixel clock: PLL5 864 MHz (bypassed while it locks), /4, /1, /3, /4 = 18 MHz.
    w32(Reg::PllVideoNum, 0);
    w32(Reg::PllVideoDenom, 1);
    w32(Reg::PllVideo, display::clock::PLL_VALUE_BYPASSED);
    if (0..TIMEOUT).any(|_| r32(regs::ANALOG_PLL_VIDEO) & display::clock::PLL_LOCK != 0) {
        w32(Reg::PllVideoClr, display::clock::PLL_BYPASS);
    }
    if r32(regs::ANALOG_MISC2) & (1 << 30) != 0 {
        w32(Reg::Misc2Clr, display::clock::MISC2_VIDEO_DIV);
    }
    w32(Reg::CcmCscdr2, (r32(regs::CCM_CSCDR2) & !display::clock::CSCDR2_MASK) | display::clock::CSCDR2_VALUE);
    w32(Reg::CcmCbcmr, (r32(regs::CCM_CBCMR) & !display::clock::CBCMR_MASK) | display::clock::CBCMR_VALUE);
    // The panel: reset, set-up (allow-listed registers only).
    panel_run(&display::panel::PREPARE);
    // The LCDIF: block reset (Linux mxsfb_reset_block), format and timing, framebuffer, run.
    w32(Reg::Lcdif(lcdif::CTRL + lcdif::CLR), lcdif::CTRL_SFTRST);
    let _ = lcdif_wait_clear(lcdif::CTRL, lcdif::CTRL_SFTRST);
    w32(Reg::Lcdif(lcdif::CTRL + lcdif::CLR), lcdif::CTRL_CLKGATE);
    let _ = lcdif_wait_clear(lcdif::CTRL, lcdif::CTRL_CLKGATE);
    w32(Reg::Lcdif(lcdif::CTRL1 + lcdif::SET), lcdif::CTRL1_FIFO_CLEAR);
    w32(Reg::Lcdif(lcdif::CTRL1 + lcdif::CLR), lcdif::CTRL1_FIFO_CLEAR);
    w32(Reg::Lcdif(lcdif::AS_CTRL), 0);
    for (off, value) in lcdif::REGS {
        w32(Reg::Lcdif(off), value);
    }
    w32(Reg::Lcdif(lcdif::VDCTRL4), lcdif::VDCTRL4_VALUE & !lcdif::VDCTRL4_SYNC_SIGNALS_ON);
    w32(Reg::Lcdif(lcdif::CUR_BUF), display::FB);
    w32(Reg::Lcdif(lcdif::NEXT_BUF), display::FB);
    let c2 = r32(lcdif::BASE + lcdif::CTRL2);
    w32(Reg::Lcdif(lcdif::CTRL2), (c2 & !lcdif::CTRL2_OUTSTANDING_MASK) | lcdif::CTRL2_OUTSTANDING_16);
    w32(Reg::Lcdif(lcdif::CTRL + lcdif::SET), lcdif::CTRL_DOTCLK_MODE);
    w32(Reg::Lcdif(lcdif::VDCTRL4), lcdif::VDCTRL4_VALUE);
    w32(Reg::Lcdif(lcdif::CTRL + lcdif::SET), lcdif::CTRL_RUN);
    // The panel on, then the backlight.
    panel_run(&display::panel::ENABLE);
    w32(Reg::PwmPadCtl, display::PWM_PAD.3);
    w32(Reg::PwmPadMux, display::PWM_PAD.2);
    w32(Reg::Pwm7Cr, 0);
    w32(Reg::Pwm7Sar, display::backlight::PWMSAR_VALUE);
    w32(Reg::Pwm7Pr, display::backlight::PWMPR_VALUE);
    w32(Reg::Pwm7Cr, display::backlight::PWMCR_VALUE);
    gpio_out(Reg::Gpio2Dr, regs::GPIO2_DR, display::gpio::BACKLIGHT_EN.1, true);
}

/// Whether [`display_on`] ran (then [`display_release`] has something to hand back).
static DISPLAY_ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The display's registers as the menu found them ([`display_save`]).
struct SavedCell(core::cell::UnsafeCell<Option<handover::Saved>>);
// SAFETY: one core, no interrupts (IRQ/FIQ masked): written once at the menu's start, read after.
unsafe impl Sync for SavedCell {}
static SAVED: SavedCell = SavedCell(core::cell::UnsafeCell::new(None));

/// The hand-over's registers (`display::handover::W`), each one of the list.
struct DisplayHw;

impl handover::Hw for DisplayHw {
    fn rd(&mut self, addr: u32) -> u32 {
        r32(addr)
    }
    fn wr(&mut self, w: handover::W, v: u32) {
        use handover::W;
        w32(
            match w {
                W::PllVideo => Reg::PllVideo,
                W::PllVideoNum => Reg::PllVideoNum,
                W::PllVideoDenom => Reg::PllVideoDenom,
                W::Misc2Set => Reg::Misc2Set,
                W::Misc2Clr => Reg::Misc2Clr,
                W::Cscdr2 => Reg::CcmCscdr2,
                W::Cbcmr => Reg::CcmCbcmr,
                W::PadMux(i) => Reg::DisplayPadMux(i),
                W::PadCtl(i) => Reg::DisplayPadCtl(i),
                W::PwmPadMux => Reg::PwmPadMux,
                W::PwmPadCtl => Reg::PwmPadCtl,
                W::HsyncDaisy => Reg::HsyncDaisy,
                W::Gpio2Dr => Reg::Gpio2Dr,
                W::Gpio2Gdir => Reg::Gpio2Gdir,
                W::Gpio3Dr => Reg::Gpio3Dr,
                W::Gpio3Gdir => Reg::Gpio3Gdir,
                W::Gpio4Gdir => Reg::Gpio4Gdir,
                W::Pwm7Cr => Reg::Pwm7Cr,
                W::Pwm7Sar => Reg::Pwm7Sar,
                W::Pwm7Pr => Reg::Pwm7Pr,
                W::Lcdif(off) => Reg::Lcdif(off),
            },
            v,
        );
    }
    fn panel(&mut self, seq: &[panel::Step]) {
        panel_run(seq);
    }
}

/// At the menu's start, before [`display_on`]: the display's registers as found (read only).
pub fn display_save() {
    let s = handover::save(&mut DisplayHw);
    // SAFETY: see `SavedCell` (written here only, before any reader).
    unsafe { *SAVED.0.get() = Some(s) };
}

/// The display handed back before every way out of the menu (`display::handover`): backlight
/// off, the panel to standby (the kernel driver's disable) and then held in its hardware reset
/// (its reset line left an output, low, until Linux's driver takes it), the LCDIF stopped and in
/// its reset, the clocks, PLL5, the other pads, PWM7 and the other GPIO lines as
/// [`display_save`] found them. Nothing if
/// the display was never turned on; at most once.
pub fn display_release() {
    if !DISPLAY_ON.swap(false, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    // SAFETY: see `SavedCell`.
    match unsafe { *SAVED.0.get() } {
        Some(s) => handover::release(&mut DisplayHw, &s, true),
        // (Never: the menu saves first. Still the panel and the LCDIF off.)
        None => {
            gpio_out(Reg::Gpio2Dr, regs::GPIO2_DR, display::gpio::BACKLIGHT_EN.1, false);
            w32(Reg::Pwm7Cr, 0);
            panel_run(&display::panel::DISABLE);
            panel_run(&display::panel::HOLD_RESET);
            w32(Reg::Lcdif(lcdif::CTRL + lcdif::CLR), lcdif::CTRL_RUN);
            w32(Reg::Lcdif(lcdif::CTRL + lcdif::SET), lcdif::CTRL_SFTRST);
        }
    }
}

/// "Power off": the SNVS drops PMIC_ON_REQ (`SNVS_LPCR` |= DP_EN | TOP, as Pr1sme's Linux
/// `syscon-poweroff`); the PF1550 then turns its rails off. Returns if it did not (the caller
/// waits and says so).
pub fn power_off() {
    w32(Reg::SnvsLpcr, r32(regs::SNVS_LPCR) | regs::LPCR_DP_EN | regs::LPCR_TOP);
}
