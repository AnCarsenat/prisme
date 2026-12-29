//! The loader's hardware, both stages' (the first stage `main.rs`, the boot menu `menu_main.rs`):
//! every register it writes goes through [`w32`] / [`w16`] and the [`Reg`] enum, whose addresses
//! are `prisme_g2_loader::regs` (the documented list), the breadcrumb included (`SRC_GPR3..8`);
//! the DCDs (HP's, and the menu image's: Pr1sme's DRAM set-up) through [`SocBus`] (only
//! [`dcd::allowed`] addresses) and the copy of an image through [`SocBus::copy_to`] (only DRAM).
//! `tools/g2/check` (`check_loader_source`) holds this file to that: `write_volatile` appears in
//! those functions only.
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
use prisme_g2_loader::display::{self, lcdif, panel};
use prisme_g2_loader::image::{DRAM_END, DRAM_START};
use prisme_g2_loader::keys::{Matrix, COLS, ROWS};
use prisme_g2_loader::page::RAW;
use prisme_g2_loader::regs;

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
    GpmiCtrl0,
    GpmiCtrl0Clr,
    GpmiTiming0,
    GpmiTiming1,
    GpmiCtrl1Set,
    GpmiCtrl1Clr,
    GpmiEccctrlSet,
    GpmiEccctrlClr,
    GpmiData,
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
            Reg::GpmiCtrl0 => regs::GPMI_CTRL0,
            Reg::GpmiCtrl0Clr => regs::GPMI_CTRL0_CLR,
            Reg::GpmiTiming0 => regs::GPMI_TIMING0,
            Reg::GpmiTiming1 => regs::GPMI_TIMING1,
            Reg::GpmiCtrl1Set => regs::GPMI_CTRL1_SET,
            Reg::GpmiCtrl1Clr => regs::GPMI_CTRL1_CLR,
            Reg::GpmiEccctrlSet => regs::GPMI_ECCCTRL_SET,
            Reg::GpmiEccctrlClr => regs::GPMI_ECCCTRL_CLR,
            Reg::GpmiData => regs::GPMI_DATA,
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
}

/// Records one breadcrumb word.
pub fn crumb(word: usize, v: u32) {
    w32(Reg::Crumb(word), v);
}

/// The step, with the magic and the flags.
#[inline(never)]
pub fn crumb_step(step: u32) {
    crumb(crumb::STEP, crumb::MAGIC | FLAGS.load(core::sync::atomic::Ordering::Relaxed) | step);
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

// --- GPMI: raw page reads, by programmed I/O -------------------------------------------------------

const CTRL0_RUN: u32 = 1 << 29;
const CTRL0_LOCK_CS: u32 = 1 << 27;
const CTRL0_WRITE: u32 = 0 << 24;
const CTRL0_READ: u32 = 1 << 24;
const CTRL0_WAIT_READY: u32 = 3 << 24;
const CTRL0_WORD8: u32 = 1 << 23;
const CTRL0_CLE: u32 = 1 << 17;
const CTRL0_ALE: u32 = 2 << 17;
const CTRL1_DEV_RESET: u32 = 1 << 3; // 1 = write-protect pin released
const ECCCTRL_ENABLE: u32 = 1 << 12;
const STAT_FIFO_EMPTY: u32 = 1 << 2;
const STAT_READY_CS0: u32 = 1 << 24;
/// The mxs blocks' soft reset and clock gate (CTRL0 of the GPMI, CTRL of the BCH).
const SFTRST: u32 = 1 << 31;
const CLKGATE: u32 = 1 << 30;

/// The only NAND commands the loader can send.
#[derive(Clone, Copy)]
enum NandCmd {
    Read0 = regs::NAND_READ0 as isize,
    ReadStart = regs::NAND_READSTART as isize,
}

/// How the GPMI's 32-bit data register delivers bytes in 8-bit mode (to be confirmed on
/// hardware; the self-test picks the one that reads the loader's own page back).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// Four bytes per 32-bit read, the first in the low byte.
    Four,
    /// One byte per read.
    One,
}

/// The NAND, read raw through the GPMI by programmed I/O: READ0, five address cycles,
/// READSTART, wait for ready, read 2112 bytes. Created by [`Gpmi::begin`], which asserts the
/// write-protect pin and turns the BCH engine off; [`Gpmi::end`] puts CTRL1 and ECCCTRL back.
pub struct Gpmi {
    ctrl1: u32,
    eccctrl: u32,
    pub packing: Packing,
    /// Why the last read failed (`boot::outcome::BUSY` .. `BUSY_AFTER`), and GPMI_STAT then.
    fault: u32,
    pub stat: u32,
    /// Bytes the last read got from the data register before it stopped.
    pub got: u32,
}

const TIMEOUT: u32 = 200_000;

fn wait_idle() -> bool {
    (0..TIMEOUT).any(|_| r32(regs::GPMI_CTRL0) & CTRL0_RUN == 0)
}

/// Whether the GPMI's clocks and its bus's (APBH) are on: only then are its registers read.
fn gpmi_clocked() -> bool {
    let g = r32(regs::CCM_CCGR4) >> 24;
    (0..4).all(|k| (g >> (2 * k)) & 3 != 0) && r32(regs::CCM_CCGR0) & regs::CCGR0_APBHDMA != 0
}

/// Whether the ROM left the GPMI running (its NAND boot, which uses the APBH-DMA): its clocks and
/// its bus's on, out of reset.
fn gpmi_running() -> bool {
    gpmi_clocked() && r32(regs::GPMI_CTRL0) & (SFTRST | CLKGATE) == 0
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
/// after the ROM's NAND boot (the controller is running then). Run again before the second way
/// of reading when the first left the controller stuck ([`gpmi_unstick`]). The clock gates of the
/// three blocks are read back on before any of them is touched (`regs::GPMI_BLOCKS`; RAM test 3,
/// install-design §9.7: #96 wrote the APBH-DMA at a wrong address). `Err`: the breadcrumb's code
/// 0x22..0x27, 0x29 (the APBH-DMA's reset), 0x2A (a gate did not read back on).
#[cfg(feature = "ramtest")]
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

/// The RAM-test build, after the first way of reading failed: if that left a transfer running
/// (CTRL0 RUN stuck: no data came), the start-up again (block resets included), so that the
/// second way is a real test and not "busy at the first command" (RAM test 2, install-design
/// §9.5). `false`: it did not come back (the second way is not tried).
#[cfg(feature = "ramtest")]
pub fn gpmi_unstick() -> bool {
    r32(regs::GPMI_CTRL0) & CTRL0_RUN == 0 || gpmi_start().is_ok()
}

/// The RAM-test build's evidence of a read that stopped in the controller: `GPMI_DEBUG2` (the
/// main and pin state machines, the BCH data handshake) and `GPMI_DEBUG3` (the device and APB
/// word counters).
#[cfg(feature = "ramtest")]
pub fn gpmi_debug() -> (u32, u32) {
    // (Only after a read: the start-up proved the GPMI clocked.)
    (r32(regs::GPMI_DEBUG2), r32(regs::GPMI_DEBUG3))
}

/// 4 + RESET: the ROM's GPMI set-up as the loader finds it (nothing of the GPMI, the APBH-DMA or
/// their clocks has been touched yet), into `SRC_GPR3..8` (`evidence::gpmi_facts`): reads only,
/// of the GPMI and the APBH only if their clocks are on. Then the caller's USB loading mode.
pub fn gpmi_facts() {
    let on = gpmi_clocked();
    for (i, a) in regs::GPMI_FACTS.iter().enumerate() {
        crumb(i, if on || *a == regs::CCM_CS2CDR { r32(*a) } else { prisme_g2_loader::evidence::FACT_GATED });
    }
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

impl Gpmi {
    /// `None` when the controller does not become usable. After the ROM's NAND boot it is running
    /// and nothing is changed but the two bits [`Gpmi::end`] puts back; otherwise (the loader came
    /// over USB: a RAM test) [`gpmi_start`] first.
    ///
    /// The state found is recorded in the breadcrumb's flags (`evidence::GPMI_*`); `Err`: the
    /// breadcrumb's code (0x22..0x28).
    pub fn begin() -> Result<Gpmi, u32> {
        use prisme_g2_loader::evidence::{GPMI_CLOCKED, GPMI_IN_RESET};
        if gpmi_clocked() {
            crumb_flags(GPMI_CLOCKED);
        }
        if !gpmi_running() {
            if gpmi_clocked() {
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
        let ctrl1 = r32(regs::GPMI_CTRL1);
        let eccctrl = r32(regs::GPMI_ECCCTRL);
        if !wait_idle() {
            return Err(0x28);
        }
        // The write-protect pin asserted while the loader reads; the BCH engine off (raw).
        w32(Reg::GpmiCtrl1Clr, CTRL1_DEV_RESET);
        w32(Reg::GpmiEccctrlClr, ECCCTRL_ENABLE);
        Ok(Gpmi { ctrl1, eccctrl, packing: Packing::Four, fault: 0, stat: 0, got: 0 })
    }

    /// Puts the two bits [`Gpmi::begin`] changed back as the ROM left them: the write-protect
    /// pin (CTRL1 DEV_RESET) and the BCH engine's enable (ECCCTRL).
    pub fn end(&mut self) {
        let _ = wait_idle();
        if self.ctrl1 & CTRL1_DEV_RESET != 0 {
            w32(Reg::GpmiCtrl1Set, CTRL1_DEV_RESET);
        }
        if self.eccctrl & ECCCTRL_ENABLE != 0 {
            w32(Reg::GpmiEccctrlSet, ECCCTRL_ENABLE);
        }
    }

    fn cmd(c: NandCmd) -> bool {
        w32(Reg::GpmiCtrl0, CTRL0_RUN | CTRL0_LOCK_CS | CTRL0_WORD8 | CTRL0_CLE | CTRL0_WRITE | 1);
        w32(Reg::GpmiData, c as u32);
        wait_idle()
    }

    fn addr(b: u8) -> bool {
        w32(Reg::GpmiCtrl0, CTRL0_RUN | CTRL0_LOCK_CS | CTRL0_WORD8 | CTRL0_ALE | CTRL0_WRITE | 1);
        w32(Reg::GpmiData, u32::from(b));
        wait_idle()
    }

    /// One raw page; 0, or why not (`boot::outcome::BUSY` .. `BUSY_AFTER`).
    fn read_page(&mut self, page: u32, raw: &mut [u8; RAW]) -> u32 {
        use prisme_g2_loader::boot::outcome;
        if !wait_idle() {
            return outcome::BUSY;
        }
        // READ0, column 0 (2 cycles), row (3 cycles), READSTART.
        let ok = Self::cmd(NandCmd::Read0)
            && Self::addr(0)
            && Self::addr(0)
            && Self::addr(page as u8)
            && Self::addr((page >> 8) as u8)
            && Self::addr((page >> 16) as u8)
            && Self::cmd(NandCmd::ReadStart);
        if !ok {
            return outcome::BUSY;
        }
        spin(200); // tWB: the chip goes busy
        w32(Reg::GpmiCtrl0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_WAIT_READY);
        if !wait_idle() || !(0..TIMEOUT).any(|_| r32(regs::GPMI_STAT) & STAT_READY_CS0 != 0) {
            return outcome::NOT_READY;
        }
        w32(Reg::GpmiCtrl0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_READ | RAW as u32);
        let mut i = 0;
        while i < RAW {
            if !(0..TIMEOUT).any(|_| r32(regs::GPMI_STAT) & STAT_FIFO_EMPTY == 0) {
                #[cfg(feature = "ramtest")]
                {
                    self.got = i as u32;
                }
                return outcome::NO_DATA;
            }
            let w = r32(regs::GPMI_DATA);
            match self.packing {
                Packing::Four => {
                    for k in 0..4 {
                        raw[i + k] = (w >> (8 * k)) as u8;
                    }
                    i += 4;
                }
                Packing::One => {
                    raw[i] = w as u8;
                    i += 1;
                }
            }
        }
        if wait_idle() {
            0
        } else {
            outcome::BUSY_AFTER
        }
    }
}

impl prisme_g2_loader::boot::Nand for Gpmi {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        self.fault = self.read_page(page, raw);
        if self.fault != 0 {
            self.stat = r32(regs::GPMI_STAT);
        }
        self.fault == 0
    }

    fn fault(&self) -> u32 {
        self.fault
    }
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
/// the ROM ignores GPR9 and boots the NAND as at power-on), then a **cold** watchdog reset
/// (`SRC_SCR` warm_rst_enable cleared): the DRAM controller Pr1sme's DCD set up goes back to its
/// reset state, so HP's DCD later runs on a clean controller, never over Pr1sme's set-up.
pub fn hp_once_reset() -> ! {
    w32(Reg::SrcGpr9, regs::HP_ONCE);
    w32(Reg::SrcGpr10, r32(regs::SRC_GPR10) & !(regs::GPR10_BMODE | regs::GPR10_PERSIST_SECONDARY));
    w32(Reg::SrcScr, r32(regs::SRC_SCR) & !regs::SCR_WARM_RESET);
    loop {
        w16(Reg::Wdog1Wcr, regs::WCR_RESET_NOW);
        spin(100_000);
    }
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

/// The ROM's own secondary boot after a warm reset: `SRC_GPR10 |= bit 30` (U-Boot `bmode
/// secondary`); the ROM boots Firmware 2 of the FCB, HP's firmware 1, with its own NAND driver.
pub fn secondary_boot() -> ! {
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

/// The display off before the loader resets the chip: backlight off, panel to standby
/// (`display::panel::DISABLE`), the LCDIF stopped.
pub fn display_off() {
    gpio_out(Reg::Gpio2Dr, regs::GPIO2_DR, display::gpio::BACKLIGHT_EN.1, false);
    w32(Reg::Pwm7Cr, 0);
    panel_run(&display::panel::DISABLE);
    w32(Reg::Lcdif(lcdif::CTRL + lcdif::CLR), lcdif::CTRL_RUN);
}

/// "Power off": the SNVS drops PMIC_ON_REQ (`SNVS_LPCR` |= DP_EN | TOP, as Pr1sme's Linux
/// `syscon-poweroff`); the PF1550 then turns its rails off. Returns if it did not (the caller
/// waits and says so).
pub fn power_off() {
    w32(Reg::SnvsLpcr, r32(regs::SNVS_LPCR) | regs::LPCR_DP_EN | regs::LPCR_TOP);
}
