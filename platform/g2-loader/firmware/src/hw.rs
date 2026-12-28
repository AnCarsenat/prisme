//! The loader's hardware: every register it writes goes through [`w32`] / [`w16`] and the
//! [`Reg`] enum, whose addresses are `prisme_g2_loader::regs` (the documented list);
//! HP's DCD through [`SocBus`] (only [`dcd::allowed`] addresses) and the copy of HP's image
//! through [`SocBus::copy_to`] (only DRAM). `tools/g2/check` (`check_loader_source`) holds this
//! file to that: `write_volatile` appears in those functions and the breadcrumb only.
//!
//! Untested on hardware: the KPP scan and the GPMI reads below are written from the i.MX6ULL
//! reference manual's register descriptions and Linux's drivers (`imx_keypad.c`,
//! `gpmi-nand`), not run on a G2 yet. The loader proves its NAND reader before trusting it
//! (`boot::self_test`: its own first page read back through it), and every wait is bounded.

use core::ptr::{read_volatile, write_volatile};

use prisme_g2_loader::boot::Memory;
use prisme_g2_loader::dcd::{self, Bus};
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
    GpmiCtrl1Set,
    GpmiCtrl1Clr,
    GpmiEccctrlSet,
    GpmiEccctrlClr,
    GpmiData,
    SrcScr,
    SrcGpr9,
    SrcGpr10,
    Wdog1Wcr,
}

impl Reg {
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
            Reg::GpmiCtrl1Set => regs::GPMI_CTRL1_SET,
            Reg::GpmiCtrl1Clr => regs::GPMI_CTRL1_CLR,
            Reg::GpmiEccctrlSet => regs::GPMI_ECCCTRL_SET,
            Reg::GpmiEccctrlClr => regs::GPMI_ECCCTRL_CLR,
            Reg::GpmiData => regs::GPMI_DATA,
            Reg::SrcScr => regs::SRC_SCR,
            Reg::SrcGpr9 => regs::SRC_GPR9,
            Reg::SrcGpr10 => regs::SRC_GPR10,
            Reg::Wdog1Wcr => regs::WDOG1_WCR,
        }) as usize
    }
}

/// Writes a 32-bit register of the list.
#[inline(never)]
pub fn w32(r: Reg, v: u32) {
    // SAFETY: a documented i.MX6ULL register of the list (`Reg`); the loader runs alone.
    unsafe { write_volatile(r.addr() as *mut u32, v) }
}

/// Writes a 16-bit register of the list (KPP, WDOG).
#[inline(never)]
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

// --- The breadcrumb: why the loader did what it did, for the facts step -----------------------

/// Where the loader leaves its breadcrumb (on-chip RAM, outside its image and stack): magic
/// `P1LD`, then the step, the choice, the error, the block the self-test found, the entry.
/// Read after a reset with U-Boot's `md.l 0x00918000 8` (`tools/g2/facts`), if the on-chip RAM
/// survived (H3). Not at the top of the on-chip RAM: U-Boot keeps its early stack and global data
/// there.
pub const CRUMB: usize = 0x0091_8000;

/// Breadcrumb word indices.
pub mod crumb {
    pub const MAGIC: usize = 0;
    pub const STEP: usize = 1;
    pub const CHOICE: usize = 2;
    pub const ERROR: usize = 3;
    pub const SELF_TEST: usize = 4;
    pub const ENTRY: usize = 5;
    pub const GPR10_AT_ENTRY: usize = 6;
    pub const KEYS: usize = 7;
}

/// Records one breadcrumb word.
pub fn crumb(word: usize, v: u32) {
    // SAFETY: the breadcrumb area of the on-chip RAM, owned by the loader (link.x).
    unsafe { write_volatile((CRUMB + 4 * word) as *mut u32, v) }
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

/// One scan (Linux `imx_keypad_scan_matrix`): per column, the rows that read low.
fn kpp_scan() -> Matrix {
    let mut m = [0u8; 8];
    for (col, out) in m.iter_mut().enumerate() {
        if COLS & (1 << col) == 0 {
            continue;
        }
        // Discharge: columns high, push-pull, then open drain again.
        w16(Reg::KppKpdr, r16(regs::KPP_KPDR) | 0xff00);
        w16(Reg::KppKpcr, r16(regs::KPP_KPCR) & !(u16::from(COLS) << 8));
        spin(1000);
        w16(Reg::KppKpcr, r16(regs::KPP_KPCR) | (u16::from(COLS) << 8));
        // This column low, the others high; sample the rows.
        w16(Reg::KppKpdr, r16(regs::KPP_KPDR) & !(1 << (8 + col)));
        spin(2000);
        *out = !(r16(regs::KPP_KPDR) as u8) & ROWS;
    }
    // Standby: columns 0.
    w16(Reg::KppKpdr, r16(regs::KPP_KPDR) & 0x00ff);
    m
}

/// The keys held now: a debounced matrix (three identical scans), or all up if the matrix never
/// settles. The KPP, its pads and its clock are put back as found.
pub fn keys_now() -> Matrix {
    let s = kpp_on();
    spin(20_000); // the pull-ups settle
    let mut d = prisme_g2_loader::keys::Debounce::default();
    let mut got = [0u8; 8];
    for _ in 0..30 {
        if let Some(m) = d.push(kpp_scan()) {
            got = m;
            break;
        }
        spin(10_000);
    }
    kpp_off(&s);
    got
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
/// CCM_CCGR4: the GPMI's clocks (gpmi_bch_apb, gpmi_bch, gpmi_io, gpmi_apb: bits 24..31).
const CCM_CCGR4: u32 = 0x020C_4078;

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
}

const TIMEOUT: u32 = 200_000;

fn wait_idle() -> bool {
    (0..TIMEOUT).any(|_| r32(regs::GPMI_CTRL0) & CTRL0_RUN == 0)
}

impl Gpmi {
    /// `None` when the GPMI's clocks are off (the ROM did not leave the controller usable):
    /// nothing is touched then.
    pub fn begin() -> Option<Gpmi> {
        let g = r32(CCM_CCGR4) >> 24;
        if (0..4).any(|k| (g >> (2 * k)) & 3 == 0) {
            return None;
        }
        let ctrl1 = r32(regs::GPMI_CTRL1);
        let eccctrl = r32(regs::GPMI_ECCCTRL);
        if !wait_idle() {
            return None;
        }
        // The write-protect pin asserted while the loader reads; the BCH engine off (raw).
        w32(Reg::GpmiCtrl1Clr, CTRL1_DEV_RESET);
        w32(Reg::GpmiEccctrlClr, ECCCTRL_ENABLE);
        Some(Gpmi { ctrl1, eccctrl, packing: Packing::Four })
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

    fn read_page(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        if !wait_idle() {
            return false;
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
            return false;
        }
        spin(200); // tWB: the chip goes busy
        w32(Reg::GpmiCtrl0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_WAIT_READY);
        if !wait_idle() || !(0..TIMEOUT).any(|_| r32(regs::GPMI_STAT) & STAT_READY_CS0 != 0) {
            return false;
        }
        w32(Reg::GpmiCtrl0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_READ | RAW as u32);
        let mut i = 0;
        while i < RAW {
            if !(0..TIMEOUT).any(|_| r32(regs::GPMI_STAT) & STAT_FIFO_EMPTY == 0) {
                return false;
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
        wait_idle()
    }
}

impl prisme_g2_loader::boot::Nand for Gpmi {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        self.read_page(page, raw)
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
