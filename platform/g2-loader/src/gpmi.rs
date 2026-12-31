//! The NAND reader: raw pages through the GPMI (the i.MX6ULL's NAND controller) driven by the
//! **APBH-DMA**, as U-Boot's `mxs_nand` and Linux's `gpmi-nand` do (install-design §9.10). The CPU
//! never touches the data register: #99's programmed-I/O reader, on a NAND boot as in the RAM
//! tests, got its command and address bytes through but never a byte of data (0x33), and neither
//! driver ever reads data by PIO. The firmware supplies the registers ([`Regs`]: `hw.rs`, the
//! documented list); the host tests drive this code against a simulated GPMI and APBH-DMA
//! ([`tests`]) that runs the chain from memory and fails the test on any access a real one could
//! hold.
//!
//! One page is one chain of four descriptors on APBH channel 0 (`imx6ul.dtsi`: the GPMI's `dmas =
//! <&dma_apbh 0>`; U-Boot `MXS_DMA_CHANNEL_AHB_APBH_GPMI0 = 0`), in the on-chip RAM (the loader's
//! stack; the ROM's NAND boot has the DMA work in the on-chip RAM too):
//!
//! | # | DMA command | GPMI CTRL0 (its PIO word) | |
//! |---|---|---|---|
//! | 0 | DMA_READ 6 bytes, CHAIN, WAIT4END, 3 PIO words | write, 8-bit, CS0, CLE, ADDRESS_INCREMENT, 6 | READ0, column 0 (2), row (3); COMPARE 0, **ECCCTRL 0** (the BCH engine off: the bytes go to memory, not to the BCH) |
//! | 1 | DMA_READ 1 byte, CHAIN, WAIT4END, 1 PIO word | write, 8-bit, CS0, CLE, 1 | READSTART |
//! | 2 | NO_DMAXFER, CHAIN, NAND_WAIT_4_READY, WAIT4END, 1 PIO word | wait for ready, 8-bit, CS0 | the chip ready |
//! | 3 | DMA_WRITE 2112 bytes, IRQ, DEC_SEM, WAIT4END, 1 PIO word | read, 8-bit, CS0, data, 2112 | the page, raw, into the reader's buffer |
//!
//! (The descriptor bits: U-Boot `asm/mach-imx/dma.h`; the CTRL0 fields: `regs-gpmi.h`; the chain as
//! `mxs_nand_cmd_ctrl` and `mxs_nand_read_buf` build it; the registers: `regs-apbh.h`, channel 0 at
//! 0x100.) Started by NXTCMDAR = the chain and SEMA = 1 with the channel's clock gate open (U-Boot
//! `mxs_dma_enable`); done when CTRL1 says the channel completed (a bounded wait), failed when CTRL2
//! says so; a chain that does not end is stopped by the channel's reset (CHANNEL_CTRL, U-Boot
//! `mxs_dma_reset`) and is a failed read ([`crate::boot::outcome`] by the descriptor it stopped on,
//! CURCMDAR), never a hang; the caller ends in the USB loading mode.
//!
//! What can hold the CPU on this bus is a register of a block whose clock is gated, or (but CTRL0)
//! of a block held in reset: [`clocked`] before the first access, before every page (HP's DCD runs
//! between two pages) and before `end`; the GPMI's and the APBH's CTRL0 read first. The data
//! register is never read or written. Every wait is a bounded poll ([`TIMEOUT`]). Before each wait
//! the reader marks the register in the trail ([`Regs::mark`]), and a wait that gives up leaves
//! the last value it read ([`Regs::seen`], the trail's word 3).

use crate::page::RAW;
use crate::regs;

pub const CTRL0_RUN: u32 = 1 << 29;
pub const CTRL0_WRITE: u32 = 0 << 24;
pub const CTRL0_READ: u32 = 1 << 24;
pub const CTRL0_WAIT_READY: u32 = 3 << 24;
pub const CTRL0_WORD8: u32 = 1 << 23;
pub const CTRL0_CLE: u32 = 1 << 17;
pub const CTRL0_ADDRESS_INCREMENT: u32 = 1 << 16;
/// 1 = the NAND's write-protect pin released.
pub const CTRL1_DEV_RESET: u32 = 1 << 3;
pub const ECCCTRL_ENABLE: u32 = 1 << 12;
/// The mxs blocks' soft reset and clock gate (CTRL0 of the GPMI, CTRL of the BCH, CTRL0 of the
/// APBH-DMA).
pub const SFTRST: u32 = 1 << 31;
pub const CLKGATE: u32 = 1 << 30;

/// The APBH-DMA descriptor's command word (U-Boot `MXS_DMA_DESC_*`).
pub mod desc {
    pub const NO_DMAXFER: u32 = 0;
    /// The DMA writes memory (a read from the device).
    pub const DMA_WRITE: u32 = 1;
    /// The DMA reads memory (a write to the device).
    pub const DMA_READ: u32 = 2;
    pub const CHAIN: u32 = 1 << 2;
    pub const IRQ: u32 = 1 << 3;
    pub const NAND_WAIT_4_READY: u32 = 1 << 5;
    pub const DEC_SEM: u32 = 1 << 6;
    pub const WAIT4END: u32 = 1 << 7;
    pub const PIO_WORDS: u32 = 12;
    pub const BYTES: u32 = 16;
}

/// Channel 0's bit in APBH CTRL0's clock gates, CTRL1's completion and CTRL2's error bits; its
/// reset bit in CHANNEL_CTRL (U-Boot `regs-apbh.h`).
pub const CH0: u32 = 1;
pub const CH0_RESET: u32 = 1 << 16;

/// Polls of a register before a wait gives up (each read answers at once: ~1 ms or more).
pub const TIMEOUT: u32 = 200_000;

/// The only NAND commands the reader can send.
#[derive(Clone, Copy)]
pub enum NandCmd {
    Read0 = regs::NAND_READ0 as isize,
    ReadStart = regs::NAND_READSTART as isize,
}

/// The registers the reader writes (the firmware maps each to its `Reg`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    Ctrl1Set,
    Ctrl1Clr,
    EccctrlSet,
    EccctrlClr,
    /// APBH-DMA: channel 0's clock gate opened (CTRL0_CLR, [`CH0`] only).
    DmaGateClr,
    /// APBH-DMA: channel 0's completion and error bits cleared (CTRL1_CLR, CTRL2_CLR, [`CH0`]).
    DmaIrqClr,
    DmaErrClr,
    /// APBH-DMA: channel 0's reset (CHANNEL_CTRL_SET, [`CH0_RESET`] only).
    DmaReset,
    /// APBH-DMA channel 0: the chain's first descriptor, then the semaphore (the start).
    DmaNext,
    DmaSema,
}

impl W {
    /// Its address (the trail's mark).
    pub fn addr(self) -> u32 {
        match self {
            W::Ctrl1Set => regs::GPMI_CTRL1_SET,
            W::Ctrl1Clr => regs::GPMI_CTRL1_CLR,
            W::EccctrlSet => regs::GPMI_ECCCTRL_SET,
            W::EccctrlClr => regs::GPMI_ECCCTRL_CLR,
            W::DmaGateClr => regs::APBH_CTRL0_CLR,
            W::DmaIrqClr => regs::APBH_CTRL1_CLR,
            W::DmaErrClr => regs::APBH_CTRL2_CLR,
            W::DmaReset => regs::APBH_CHANNEL_CTRL_SET,
            W::DmaNext => regs::APBH_CH0_NXTCMDAR,
            W::DmaSema => regs::APBH_CH0_SEMA,
        }
    }
}

/// The registers, as the firmware gives them.
pub trait Regs {
    /// Reads a register (the GPMI's, the APBH-DMA's, or the CCM's clock gates).
    fn rd(&mut self, addr: u32) -> u32;
    /// Writes a register of the list.
    fn wr(&mut self, w: W, v: u32);
    /// The bus address of memory the DMA reads or writes (the firmware: the address itself; the
    /// MMU is off).
    fn bus(&mut self, p: *const u32) -> u32 {
        p as usize as u32
    }
    /// Memory written by the CPU reaches the bus before the DMA starts, and the DMA's writes are
    /// seen after it ends (the firmware: `dsb`).
    fn barrier(&mut self) {}
    /// Memory the CPU wrote and the DMA is about to read (`len` bytes at `p`: the chain, the
    /// command bytes) made visible to it: the boot menu, which runs with its data cache on,
    /// cleans those lines; with the cache off (the first stage) nothing to do.
    fn dma_reads(&mut self, _p: *const u8, _len: usize) {}
    /// Memory the DMA writes (the page): before the DMA (`after` false) no dirty line left over
    /// it that a later eviction would write over the DMA's bytes; after it (`after` true) no
    /// stale line, so the CPU reads what the DMA wrote. Nothing to do with the cache off.
    fn dma_writes(&mut self, _p: *const u8, _len: usize, _after: bool) {}
    /// The trail: `v` is what the reader is about to access ([`crate::trail`]).
    fn mark(&mut self, _v: u32) {}
    /// The trail: the last value a wait that gave up read.
    fn seen(&mut self, _v: u32) {}
    /// The trail: the bytes of the page that came so far.
    fn progress(&mut self, _bytes: u32) {}
}

/// Whether the GPMI's clocks (CCGR4 CG12..15) and its bus's, the APBH-DMA's (CCGR0 CG2), are on:
/// only then is any GPMI or APBH register read.
pub fn clocked<R: Regs>(r: &mut R) -> bool {
    let g = r.rd(regs::CCM_CCGR4) >> 24;
    (0..4).all(|k| (g >> (2 * k)) & 3 != 0) && r.rd(regs::CCM_CCGR0) & regs::CCGR0_APBHDMA != 0
}

/// Whether the GPMI and the APBH-DMA are clocked and out of reset (their CTRL0 read first, the
/// rest only then).
pub fn running<R: Regs>(r: &mut R) -> bool {
    clocked(r) && {
        r.mark(regs::GPMI_CTRL0);
        r.rd(regs::GPMI_CTRL0) & (SFTRST | CLKGATE) == 0 && r.rd(regs::APBH_CTRL0) & (SFTRST | CLKGATE) == 0
    }
}

/// A bounded wait until `addr & mask == want`; if it gives up, the last value read to the trail.
fn wait<R: Regs>(r: &mut R, addr: u32, mask: u32, want: u32) -> bool {
    r.mark(addr);
    let mut v = 0;
    if (0..TIMEOUT).any(|_| {
        v = r.rd(addr);
        v & mask == want
    }) {
        return true;
    }
    r.seen(v);
    false
}

/// One DMA descriptor (U-Boot `struct mxs_dma_cmd`): the next descriptor's address, the command,
/// the buffer's address, then the PIO words loaded into the GPMI's CTRL0, COMPARE, ECCCTRL; padded
/// to 32 bytes (the DMA reads only the words the command names; the index of a descriptor from
/// its address is then a shift: no division routine in the first stage).
#[repr(C, align(32))]
#[derive(Clone, Copy)]
pub struct Desc {
    pub next: u32,
    pub cmd: u32,
    pub buf: u32,
    pub pio: [u32; 3],
}

const NO_DESC: Desc = Desc { next: 0, cmd: 0, buf: 0, pio: [0; 3] };
const _: () = assert!(core::mem::size_of::<Desc>() == 32);

/// The NAND, read raw through the GPMI and the APBH-DMA. Opened by [`Gpmi::open`] (both running,
/// as the ROM's NAND boot leaves them), which asserts the write-protect pin, turns the BCH engine
/// off and resets DMA channel 0; [`Gpmi::end`] puts CTRL1's DEV_RESET and ECCCTRL back.
pub struct Gpmi<R: Regs> {
    pub regs: R,
    ctrl1: u32,
    eccctrl: u32,
    /// Why the last read failed (`boot::outcome`), and GPMI_STAT then.
    fault: u32,
    pub stat: u32,
    /// After a failed chain the descriptor it stopped on (0..3; 4: not one of them, the chain never
    /// started), else the bytes read.
    pub got: u32,
    chain: [Desc; 4],
    /// READ0, the five address bytes, READSTART (descriptors 0 and 1).
    cmd: [u32; 2],
}

impl<R: Regs> Gpmi<R> {
    /// The controller and its DMA as the ROM's NAND boot left them (running: [`running`]), else
    /// `Err(0x20)`; `Err(0x28)` if the GPMI stays busy.
    pub fn open(mut regs: R) -> Result<Gpmi<R>, u32> {
        if !running(&mut regs) {
            return Err(0x20);
        }
        regs.mark(regs::GPMI_CTRL1);
        let ctrl1 = regs.rd(regs::GPMI_CTRL1);
        let eccctrl = regs.rd(regs::GPMI_ECCCTRL);
        if !wait(&mut regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            return Err(0x28);
        }
        // The write-protect pin asserted while the loader reads; the BCH engine off (raw; the
        // chain's ECCCTRL word is 0 as well).
        regs.wr(W::Ctrl1Clr, CTRL1_DEV_RESET);
        regs.wr(W::EccctrlClr, ECCCTRL_ENABLE);
        let mut g = Gpmi { regs, ctrl1, eccctrl, fault: 0, stat: 0, got: 0, chain: [NO_DESC; 4], cmd: [0; 2] };
        // Whatever the ROM's last chain left on channel 0: reset (the bit clears itself when the
        // reset is done; Linux and U-Boot do not wait for it), its bits cleared.
        g.dma_reset();
        Ok(g)
    }

    /// Channel 0's reset (U-Boot `mxs_dma_reset`), then its completion and error bits cleared.
    fn dma_reset(&mut self) {
        self.regs.wr(W::DmaReset, CH0_RESET);
        let _ = wait(&mut self.regs, regs::APBH_CHANNEL_CTRL, CH0_RESET, 0);
        self.regs.wr(W::DmaIrqClr, CH0);
        self.regs.wr(W::DmaErrClr, CH0);
    }

    /// Puts the two bits [`Gpmi::open`] changed back as found: the write-protect pin (CTRL1
    /// DEV_RESET) and the BCH engine's enable (ECCCTRL). Not if the clocks went off meanwhile.
    pub fn end(&mut self) {
        if !clocked(&mut self.regs) || !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            return;
        }
        if self.ctrl1 & CTRL1_DEV_RESET != 0 {
            self.regs.wr(W::Ctrl1Set, CTRL1_DEV_RESET);
        }
        // (The chain's first descriptor wrote ECCCTRL 0: all of it put back.)
        if self.eccctrl != 0 {
            self.regs.wr(W::EccctrlSet, self.eccctrl);
        }
    }

    /// One raw page; 0, or why not (`boot::outcome`).
    fn read_page(&mut self, page: u32, raw: &mut [u8; RAW]) -> u32 {
        use crate::boot::outcome;
        self.got = 0;
        self.regs.mark(crate::trail::PAGE_TAG | page);
        self.regs.progress(0);
        // The clocks again (HP's DCD, run between two pages, writes the CCM), then the controller
        // idle.
        if !clocked(&mut self.regs) || !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            return outcome::BUSY;
        }
        // READ0, column 0 (2 bytes), row (3 bytes), READSTART: bytes in memory order.
        self.cmd = [
            NandCmd::Read0 as u32 | (page & 0xff) << 24,
            ((page >> 8) & 0xff) | ((page >> 16) & 0xff) << 8 | (NandCmd::ReadStart as u32) << 16,
        ];
        let c = self.regs.bus(self.cmd.as_ptr());
        let d = self.regs.bus(self.chain.as_ptr() as *const u32);
        let buf = self.regs.bus(raw.as_ptr() as *const u32);
        if buf & 3 != 0 {
            // (Never: `boot::Reader` aligns it. The DMA writes words.)
            return outcome::BUSY;
        }
        let size = core::mem::size_of::<Desc>() as u32;
        let pio = |n: u32| n << desc::PIO_WORDS;
        let cmd = desc::DMA_READ | desc::CHAIN | desc::WAIT4END;
        self.chain = [
            Desc {
                next: d + size,
                cmd: cmd | pio(3) | 6 << desc::BYTES,
                buf: c,
                pio: [CTRL0_WORD8 | CTRL0_WRITE | CTRL0_CLE | CTRL0_ADDRESS_INCREMENT | 6, 0, 0],
            },
            Desc {
                next: d + 2 * size,
                cmd: cmd | pio(1) | 1 << desc::BYTES,
                buf: c + 6,
                pio: [CTRL0_WORD8 | CTRL0_WRITE | CTRL0_CLE | 1, 0, 0],
            },
            Desc {
                next: d + 3 * size,
                cmd: desc::NO_DMAXFER | desc::CHAIN | desc::NAND_WAIT_4_READY | desc::WAIT4END | pio(1),
                buf: 0,
                pio: [CTRL0_WORD8 | CTRL0_WAIT_READY, 0, 0],
            },
            Desc {
                next: 0,
                cmd: desc::DMA_WRITE
                    | desc::IRQ
                    | desc::DEC_SEM
                    | desc::WAIT4END
                    | pio(1)
                    | (RAW as u32) << desc::BYTES,
                buf,
                pio: [CTRL0_WORD8 | CTRL0_READ | RAW as u32, 0, 0],
            },
        ];
        self.regs.dma_reads(self.chain.as_ptr() as *const u8, core::mem::size_of_val(&self.chain));
        self.regs.dma_reads(self.cmd.as_ptr() as *const u8, core::mem::size_of_val(&self.cmd));
        self.regs.dma_writes(raw.as_ptr(), RAW, false);
        self.regs.barrier();
        self.regs.wr(W::DmaIrqClr, CH0);
        self.regs.wr(W::DmaErrClr, CH0);
        self.regs.wr(W::DmaNext, d);
        self.regs.wr(W::DmaGateClr, CH0);
        self.regs.wr(W::DmaSema, 1);
        // Done (channel 0's completion) or failed (its error), or neither in time.
        let done = wait(&mut self.regs, regs::APBH_CTRL1, CH0, CH0);
        self.regs.barrier();
        self.regs.dma_writes(raw.as_ptr(), RAW, true);
        let err = self.regs.rd(regs::APBH_CTRL2) & CH0 != 0;
        if done && !err {
            if !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
                return outcome::BUSY_AFTER;
            }
            self.regs.wr(W::DmaIrqClr, CH0);
            self.got = RAW as u32;
            self.regs.progress(RAW as u32);
            return 0;
        }
        // Which descriptor it stopped on (CURCMDAR) to the trail; then the channel reset.
        let at = self.regs.rd(regs::APBH_CH0_CURCMDAR);
        self.regs.seen(at);
        let cur = at.wrapping_sub(d) >> 5;
        self.got = cur.min(4);
        self.dma_reset();
        if err {
            return outcome::DMA_ERROR;
        }
        // (Outside the chain: it never started.)
        match cur {
            2 => outcome::NOT_READY,
            3 => outcome::NO_DATA,
            _ => outcome::BUSY,
        }
    }

    /// [`Gpmi::read_page`]'s first half, for the boot menu's read-ahead ([`Ahead`]): the chain
    /// for `page` into `raw` built and started, and its bus address; or why not (then nothing was
    /// started). [`Gpmi::finish`] ends it; nothing may touch `raw` in between (the DMA writes it).
    /// The same code as `read_page` up to the start (kept apart so that the first stage's
    /// `read_page` stays as RAM-tested; a test compares the two, access by access).
    pub fn start(&mut self, page: u32, raw: &mut [u8; RAW]) -> Result<u32, u32> {
        use crate::boot::outcome;
        self.got = 0;
        self.regs.mark(crate::trail::PAGE_TAG | page);
        self.regs.progress(0);
        // The clocks again (HP's DCD, run between two pages, writes the CCM), then the controller
        // idle.
        if !clocked(&mut self.regs) || !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            return Err(outcome::BUSY);
        }
        // READ0, column 0 (2 bytes), row (3 bytes), READSTART: bytes in memory order.
        self.cmd = [
            NandCmd::Read0 as u32 | (page & 0xff) << 24,
            ((page >> 8) & 0xff) | ((page >> 16) & 0xff) << 8 | (NandCmd::ReadStart as u32) << 16,
        ];
        let c = self.regs.bus(self.cmd.as_ptr());
        let d = self.regs.bus(self.chain.as_ptr() as *const u32);
        let buf = self.regs.bus(raw.as_ptr() as *const u32);
        if buf & 3 != 0 {
            // (Never: `boot::Reader` aligns it. The DMA writes words.)
            return Err(outcome::BUSY);
        }
        let size = core::mem::size_of::<Desc>() as u32;
        let pio = |n: u32| n << desc::PIO_WORDS;
        let cmd = desc::DMA_READ | desc::CHAIN | desc::WAIT4END;
        self.chain = [
            Desc {
                next: d + size,
                cmd: cmd | pio(3) | 6 << desc::BYTES,
                buf: c,
                pio: [CTRL0_WORD8 | CTRL0_WRITE | CTRL0_CLE | CTRL0_ADDRESS_INCREMENT | 6, 0, 0],
            },
            Desc {
                next: d + 2 * size,
                cmd: cmd | pio(1) | 1 << desc::BYTES,
                buf: c + 6,
                pio: [CTRL0_WORD8 | CTRL0_WRITE | CTRL0_CLE | 1, 0, 0],
            },
            Desc {
                next: d + 3 * size,
                cmd: desc::NO_DMAXFER | desc::CHAIN | desc::NAND_WAIT_4_READY | desc::WAIT4END | pio(1),
                buf: 0,
                pio: [CTRL0_WORD8 | CTRL0_WAIT_READY, 0, 0],
            },
            Desc {
                next: 0,
                cmd: desc::DMA_WRITE
                    | desc::IRQ
                    | desc::DEC_SEM
                    | desc::WAIT4END
                    | pio(1)
                    | (RAW as u32) << desc::BYTES,
                buf,
                pio: [CTRL0_WORD8 | CTRL0_READ | RAW as u32, 0, 0],
            },
        ];
        self.regs.dma_reads(self.chain.as_ptr() as *const u8, core::mem::size_of_val(&self.chain));
        self.regs.dma_reads(self.cmd.as_ptr() as *const u8, core::mem::size_of_val(&self.cmd));
        self.regs.dma_writes(raw.as_ptr(), RAW, false);
        self.regs.barrier();
        self.regs.wr(W::DmaIrqClr, CH0);
        self.regs.wr(W::DmaErrClr, CH0);
        self.regs.wr(W::DmaNext, d);
        self.regs.wr(W::DmaGateClr, CH0);
        self.regs.wr(W::DmaSema, 1);
        Ok(d)
    }

    /// [`Gpmi::read_page`]'s second half: the chain [`Gpmi::start`] started on `raw` (at bus
    /// address `d`) waited for and ended; 0, or why not (`boot::outcome`; `got` and the trail as
    /// `read_page` leaves them).
    pub fn finish(&mut self, d: u32, raw: &[u8; RAW]) -> u32 {
        use crate::boot::outcome;
        // Done (channel 0's completion) or failed (its error), or neither in time.
        let done = wait(&mut self.regs, regs::APBH_CTRL1, CH0, CH0);
        self.regs.barrier();
        self.regs.dma_writes(raw.as_ptr(), RAW, true);
        let err = self.regs.rd(regs::APBH_CTRL2) & CH0 != 0;
        if done && !err {
            if !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
                return outcome::BUSY_AFTER;
            }
            self.regs.wr(W::DmaIrqClr, CH0);
            self.got = RAW as u32;
            self.regs.progress(RAW as u32);
            return 0;
        }
        // Which descriptor it stopped on (CURCMDAR) to the trail; then the channel reset.
        let at = self.regs.rd(regs::APBH_CH0_CURCMDAR);
        self.regs.seen(at);
        let cur = at.wrapping_sub(d) >> 5;
        self.got = cur.min(4);
        self.dma_reset();
        if err {
            return outcome::DMA_ERROR;
        }
        // (Outside the chain: it never started.)
        match cur {
            2 => outcome::NOT_READY,
            3 => outcome::NO_DATA,
            _ => outcome::BUSY,
        }
    }
}

impl<R: Regs> crate::boot::Nand for Gpmi<R> {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        self.fault = self.read_page(page, raw);
        if self.fault != 0 {
            // (STAT only if the clocks are still on.)
            self.stat = if clocked(&mut self.regs) { self.regs.rd(regs::GPMI_STAT) } else { 0 };
        }
        self.fault == 0
    }

    fn fault(&self) -> u32 {
        self.fault
    }
}

/// A page buffer on cache lines of its own (64 bytes on the Cortex-A7; 2112 = 33 of them): the
/// DMA writes it while the CPU works on other memory.
#[repr(C, align(64))]
pub struct LineBuf(pub [u8; RAW]);

/// The boot menu's NAND reader with one page read ahead (2026-12-31: the menu's load of Pr1sme,
/// ~14 000 pages, waited for each page's ~0.2 ms on the bus and then worked on it, one after the
/// other): [`crate::boot::Nand::prefetch`] starts the next page's chain into a buffer of its own
/// ([`Gpmi::start`]) right after a page came, the CPU decodes, hashes and copies meanwhile, and
/// the next [`crate::boot::Nand::read_raw`] of that page waits for it ([`Gpmi::finish`]) and
/// copies it. A read of any other page first ends the one in flight, then reads as [`Gpmi`] does.
/// At most one chain is ever running, and [`Ahead::end`] waits for it before the controller is
/// put back: nothing of the DMA's is left running when the menu starts U-Boot. The first stage
/// keeps [`Gpmi`] alone.
pub struct Ahead<R: Regs> {
    pub g: Gpmi<R>,
    buf: LineBuf,
    /// The page being read into `buf`, and its chain's bus address.
    pending: Option<(u32, u32)>,
}

impl<R: Regs> Ahead<R> {
    pub fn new(g: Gpmi<R>) -> Ahead<R> {
        Ahead { g, buf: LineBuf([0; RAW]), pending: None }
    }

    /// The read in flight, if any, waited for: its page and its result (0, or why not).
    fn settle(&mut self) -> Option<(u32, u32)> {
        let (page, d) = self.pending.take()?;
        Some((page, self.g.finish(d, &self.buf.0)))
    }

    /// The read in flight ended, then the controller put back ([`Gpmi::end`]).
    pub fn end(&mut self) {
        let _ = self.settle();
        self.g.end();
    }
}

impl<R: Regs> crate::boot::Nand for Ahead<R> {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; RAW]) -> bool {
        if let Some((p, r)) = self.settle() {
            if p == page {
                self.g.fault = r;
                if r == 0 {
                    raw.copy_from_slice(&self.buf.0);
                    return true;
                }
                self.g.stat = if clocked(&mut self.g.regs) { self.g.regs.rd(regs::GPMI_STAT) } else { 0 };
                return false;
            }
        }
        self.g.read_raw(page, raw)
    }

    fn prefetch(&mut self, page: u32) {
        let _ = self.settle();
        if let Ok(d) = self.g.start(page, &mut self.buf.0) {
            self.pending = Some((page, d));
        }
    }

    fn fault(&self) -> u32 {
        self.g.fault
    }
}

#[cfg(test)]
mod tests {
    //! A simulated GPMI and APBH-DMA: the reader's every access is checked against what would
    //! stall a real controller (the test panics: "STALL"), its chain is run as the DMA would (the
    //! descriptors and the command bytes read from memory, the page written to the buffer), and
    //! its waits are bounded whatever the controller does.
    use super::*;
    use crate::boot::{outcome, Nand};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Fault {
        None,
        /// The clock gates off.
        Gated,
        /// The GPMI held in reset.
        InReset,
        /// The chain never runs (the DMA never answers).
        Dead,
        /// The chip never ready: the chain stops at descriptor 2.
        NeverReady,
        /// No data: the chain stops at descriptor 3.
        NoData,
        /// The DMA reports an error at descriptor 3.
        Error,
        /// HP's DCD gated the clocks after the first page.
        GatedAfterFirst,
    }

    struct Sim {
        fault: Fault,
        gated: bool,
        page: Vec<u8>,
        /// Bus address -> host address (the reader's memory, as the DMA sees it).
        map: Vec<(u32, usize)>,
        next: u32,
        irq: bool,
        err: bool,
        cur: u32,
        gate_open: bool,
        sent: Vec<(bool, u8)>,
        pio: Vec<[u32; 3]>,
        accesses: usize,
        marks: Vec<u32>,
        seen: Vec<u32>,
        ctrl1: u32,
        eccctrl: u32,
        gate_later: bool,
        /// The cache maintenance asked for: (what, host address, bytes).
        cache: Vec<(&'static str, usize, usize)>,
    }

    impl Sim {
        fn new(fault: Fault) -> Sim {
            Sim {
                fault,
                gated: fault == Fault::Gated,
                page: (0..RAW).map(|i| (i * 7 + 3) as u8).collect(),
                map: Vec::new(),
                next: 0,
                irq: false,
                err: false,
                cur: 0,
                gate_open: false,
                sent: Vec::new(),
                pio: Vec::new(),
                accesses: 0,
                marks: Vec::new(),
                seen: Vec::new(),
                ctrl1: CTRL1_DEV_RESET | 4,
                eccctrl: ECCCTRL_ENABLE,
                gate_later: false,
                cache: Vec::new(),
            }
        }

        fn check(&mut self, addr: u32) {
            self.accesses += 1;
            assert!(self.accesses < 20_000_000, "unbounded");
            assert!(addr != regs::GPMI_DATA, "the CPU touched GPMI_DATA");
            if (0x0180_4000..0x0180_8000).contains(&addr) {
                assert!(!self.gated, "STALL: a GPMI/APBH access ({addr:#x}) with its clocks gated");
                assert!(
                    self.fault != Fault::InReset || addr == regs::GPMI_CTRL0,
                    "STALL: a GPMI register ({addr:#x}) read while the block is in reset"
                );
            }
        }

        fn host(&self, bus: u32) -> usize {
            let (b, h) = self
                .map
                .iter()
                .copied()
                .rfind(|(b, _)| *b <= bus && bus < *b + 0x1_0000)
                .expect("a DMA address the reader never gave");
            h + (bus - b) as usize
        }

        /// The DMA runs the chain from NXTCMDAR (the semaphore was raised).
        fn run(&mut self) {
            if self.fault == Fault::Dead || !self.gate_open {
                return;
            }
            let mut at = self.next;
            for k in 0.. {
                self.cur = at;
                // SAFETY: the reader's descriptors, alive during the read (the test's memory).
                let d: Desc = unsafe { *(self.host(at) as *const Desc) };
                let words = d.cmd >> desc::PIO_WORDS & 0xf;
                self.pio.push(d.pio);
                assert!(words >= 1 && d.pio[0] & CTRL0_RUN == 0, "PIO word 0 with RUN (the DMA starts the GPMI)");
                if words >= 3 {
                    assert_eq!(d.pio[2] & ECCCTRL_ENABLE, 0, "the BCH engine on for a raw read");
                }
                let bytes = (d.cmd >> desc::BYTES) as usize;
                assert_eq!(bytes as u32, d.pio[0] & 0xffff, "the DMA's count and the GPMI's XFER_COUNT differ");
                match (k, self.fault) {
                    (2, Fault::NeverReady) | (3, Fault::NoData) => return,
                    (3, Fault::Error) => {
                        self.err = true;
                        return;
                    }
                    _ => {}
                }
                match d.cmd & 3 {
                    desc::DMA_READ => {
                        for i in 0..bytes {
                            // SAFETY: the command bytes the descriptor names.
                            let b = unsafe { *((self.host(d.buf) + i) as *const u8) };
                            self.sent.push((d.pio[0] & CTRL0_ADDRESS_INCREMENT != 0 && i > 0, b));
                        }
                    }
                    desc::DMA_WRITE => {
                        for i in 0..bytes {
                            // SAFETY: the reader's raw buffer, RAW bytes.
                            unsafe { *((self.host(d.buf) + i) as *mut u8) = self.page[i] };
                        }
                        if self.fault == Fault::GatedAfterFirst {
                            // (Gated by "HP's DCD" before the next page: at the next look at the
                            // gates.)
                            self.gate_later = true;
                        }
                    }
                    _ => {}
                }
                if d.cmd & desc::IRQ != 0 {
                    self.irq = true;
                }
                if d.cmd & desc::CHAIN == 0 {
                    return;
                }
                at = d.next;
            }
        }
    }

    impl Regs for Sim {
        fn rd(&mut self, addr: u32) -> u32 {
            self.check(addr);
            match addr {
                regs::CCM_CCGR4 | regs::CCM_CCGR0 => {
                    self.gated |= self.gate_later;
                    if self.gated {
                        0
                    } else {
                        0xffff_ffff
                    }
                }
                regs::GPMI_CTRL0 => {
                    if self.fault == Fault::InReset {
                        SFTRST | CLKGATE
                    } else {
                        0
                    }
                }
                regs::APBH_CTRL0 | regs::APBH_CHANNEL_CTRL => 0,
                regs::GPMI_CTRL1 => self.ctrl1,
                regs::GPMI_ECCCTRL => self.eccctrl,
                regs::GPMI_STAT => 1,
                regs::APBH_CTRL1 => u32::from(self.irq),
                regs::APBH_CTRL2 => u32::from(self.err),
                regs::APBH_CH0_CURCMDAR => self.cur,
                _ => panic!("read of {addr:#x}"),
            }
        }

        fn wr(&mut self, w: W, v: u32) {
            self.check(w.addr());
            match w {
                W::Ctrl1Set => self.ctrl1 |= v,
                W::Ctrl1Clr => self.ctrl1 &= !v,
                W::EccctrlSet => self.eccctrl |= v,
                W::EccctrlClr => self.eccctrl &= !v,
                W::DmaGateClr => {
                    assert_eq!(v, CH0);
                    self.gate_open = true;
                }
                W::DmaIrqClr => self.irq = false,
                W::DmaErrClr => self.err = false,
                W::DmaReset => assert_eq!(v, CH0_RESET),
                W::DmaNext => self.next = v,
                W::DmaSema => {
                    assert_eq!(v, 1);
                    self.run();
                }
            }
        }

        fn bus(&mut self, p: *const u32) -> u32 {
            // A distinct small bus address for each host pointer the reader gives.
            let b = 0x0090_0000 + 0x1_0000 * self.map.len() as u32;
            self.map.push((b, p as usize));
            b
        }

        fn mark(&mut self, v: u32) {
            self.marks.push(v);
        }

        fn dma_reads(&mut self, p: *const u8, len: usize) {
            self.cache.push(("to", p as usize, len));
        }

        fn dma_writes(&mut self, p: *const u8, len: usize, after: bool) {
            self.cache.push((if after { "after" } else { "before" }, p as usize, len));
        }

        fn seen(&mut self, v: u32) {
            self.seen.push(v);
        }
    }

    fn open(f: Fault) -> Result<Gpmi<Sim>, u32> {
        Gpmi::open(Sim::new(f))
    }

    #[test]
    fn a_page_is_read_by_the_dma_with_read0_the_address_and_readstart() {
        let mut g = open(Fault::None).unwrap();
        assert_eq!(g.regs.ctrl1 & CTRL1_DEV_RESET, 0, "the write-protect pin asserted");
        assert_eq!(g.regs.eccctrl & ECCCTRL_ENABLE, 0, "raw");
        let mut raw = [0u8; RAW];
        assert!(g.read_raw(0x01_2345, &mut raw));
        assert_eq!(&raw[..], &g.regs.page[..]);
        assert_eq!(
            g.regs.sent,
            [(false, 0x00), (true, 0), (true, 0), (true, 0x45), (true, 0x23), (true, 0x01), (false, 0x30)]
        );
        // U-Boot's words: write, 8-bit, CS0, CLE, address increment, 6; READSTART; wait for
        // ready; read, data, 2112.
        let p: Vec<u32> = g.regs.pio.iter().map(|w| w[0]).collect();
        assert_eq!(p, [0x0083_0006, 0x0082_0001, 0x0380_0000, 0x0180_0000 | RAW as u32]);
        assert!(g.regs.marks.contains(&(crate::trail::PAGE_TAG | 0x01_2345)));
        // The cache maintenance around the DMA: the chain and the command bytes cleaned, the
        // page's buffer before and after.
        let raw_at = raw.as_ptr() as usize;
        let kinds: Vec<(&str, usize)> = g.regs.cache.iter().map(|c| (c.0, c.2)).collect();
        assert_eq!(kinds, [("to", 128), ("to", 8), ("before", RAW), ("after", RAW)]);
        assert!(g.regs.cache[2..].iter().all(|c| c.1 == raw_at));
        assert!(g.read_raw(64, &mut raw), "a second page: the chain built again");
        g.end();
        assert_ne!(g.regs.ctrl1 & CTRL1_DEV_RESET, 0, "put back as found");
        assert_ne!(g.regs.eccctrl & ECCCTRL_ENABLE, 0);
    }

    /// The read-ahead's halves do what `read_page` does, access by access, for every fault; a
    /// page read ahead is the page; any other page is read as before; `end` leaves no chain.
    #[test]
    fn the_read_ahead_is_read_page_in_two_halves() {
        let trace = |g: &Gpmi<Sim>| {
            (g.regs.sent.clone(), g.regs.pio.clone(), g.regs.marks.clone(), g.regs.seen.clone(), g.got, g.fault)
        };
        for f in [Fault::None, Fault::Dead, Fault::NeverReady, Fault::NoData, Fault::Error, Fault::GatedAfterFirst] {
            let mut a = open(f).unwrap();
            let mut b = open(f).unwrap();
            for page in [64u32, 65] {
                let mut ra = [0u8; RAW];
                let ok = a.read_raw(page, &mut ra);
                let mut rb = LineBuf([0; RAW]);
                let r = match b.start(page, &mut rb.0) {
                    Ok(d) => b.finish(d, &rb.0),
                    Err(e) => e,
                };
                b.fault = r;
                assert_eq!(ok, r == 0, "{f:?}");
                assert_eq!(trace(&a), trace(&b), "{f:?} page {page}");
                if ok {
                    assert_eq!(ra, rb.0);
                }
            }
            let kinds = |g: &Gpmi<Sim>| g.regs.cache.iter().map(|c| (c.0, c.2)).collect::<Vec<_>>();
            assert_eq!(kinds(&a), kinds(&b), "{f:?}: the same cache maintenance");
        }
        // The wrapper: read ahead, then that page (no new chain), then another page, then end.
        let mut n = Ahead::new(open(Fault::None).unwrap());
        let mut raw = [0u8; RAW];
        assert!(n.read_raw(10, &mut raw));
        n.prefetch(11);
        let chains = n.g.regs.pio.len();
        n.g.regs.page[0] = 0x5a; // (the page already came: this change is not in it)
        assert!(n.read_raw(11, &mut raw));
        assert_eq!(n.g.regs.pio.len(), chains, "the page read ahead: no new chain");
        assert_eq!(raw[0], 3, "the bytes the chain brought");
        n.prefetch(12);
        assert!(n.read_raw(40, &mut raw), "another page than the one ahead: read anyway");
        assert_eq!(raw[0], 0x5a);
        assert!(n.g.regs.marks.contains(&(crate::trail::PAGE_TAG | 12)) && n.pending.is_none());
        n.prefetch(41);
        n.end();
        assert!(n.pending.is_none(), "end waits for the chain in flight");
        assert_ne!(n.g.regs.ctrl1 & CTRL1_DEV_RESET, 0, "then puts the controller back");
        // A page read ahead that fails is a failed read, with its outcome.
        let mut n = Ahead::new(open(Fault::NoData).unwrap());
        n.prefetch(5);
        assert!(!n.read_raw(5, &mut raw));
        assert_eq!(n.fault(), outcome::NO_DATA);
        n.end();
    }

    #[test]
    fn a_controller_that_misbehaves_gives_an_outcome_never_a_stall() {
        assert_eq!(open(Fault::Gated).err(), Some(0x20), "nothing of the GPMI touched");
        assert_eq!(open(Fault::InReset).err(), Some(0x20), "only CTRL0 read");
        for (f, want, at) in [
            (Fault::Dead, outcome::BUSY, 4),
            (Fault::NeverReady, outcome::NOT_READY, 2),
            (Fault::NoData, outcome::NO_DATA, 3),
            (Fault::Error, outcome::DMA_ERROR, 3),
        ] {
            let mut g = open(f).unwrap();
            let mut raw = [0u8; RAW];
            assert!(!g.read_raw(64, &mut raw), "{f:?}");
            assert_eq!((g.fault(), g.got), (want, at), "{f:?}: the outcome and the descriptor it stopped on");
            assert!(!g.regs.seen.is_empty(), "{f:?}: the last value seen recorded");
            assert!(!g.read_raw(65, &mut raw), "{f:?}: again a failure, no stall");
            g.end();
        }
        let mut g = open(Fault::GatedAfterFirst).unwrap();
        let mut raw = [0u8; RAW];
        assert!(g.read_raw(1, &mut raw));
        assert!(!g.read_raw(2, &mut raw));
        assert_eq!(g.fault(), outcome::BUSY);
        g.end();
    }
}
