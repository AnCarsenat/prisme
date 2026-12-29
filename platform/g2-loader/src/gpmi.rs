//! The NAND reader: raw pages through the GPMI (the i.MX6ULL's NAND controller) by programmed
//! I/O, written so that **no access it makes can stall the bus** (install-design §9.9). The
//! firmware supplies the registers ([`Regs`]: `hw.rs`, the documented list); the host tests drive
//! the same code against a simulated controller ([`tests`]) that fails the test on any access a
//! real one could hold forever.
//!
//! What can hold the CPU on this bus (an AXI/APBH access that is never answered; no exception
//! is taken, so no vector catches it: the 4b and #97 hangs, black screen, nothing on USB):
//!
//! | Access | When it can stall | Here |
//! |---|---|---|
//! | any GPMI/APBH register | its clock gated (CCGR4 CG12..15, CCGR0 CG2) | [`clocked`] before the first access and before every page |
//! | GPMI registers but CTRL0 | the block held in reset or its clock gated by CTRL0 (SFTRST, CLKGATE) | [`running`]: CTRL0 is read first |
//! | `GPMI_DATA` read (PIO) | the data FIFO empty: the read waits for a byte | only after `STAT` says the FIFO is not empty (bounded wait) |
//! | `GPMI_DATA` write (PIO) | the data FIFO full: the write waits for room | only after `STAT` says it is not full (bounded wait), and only inside a write command |
//!
//! Every wait is a bounded poll ([`TIMEOUT`] reads of a register that answers at once). A command
//! that does not end, a chip that never says ready, data that never comes: a failed read with
//! its [`crate::boot::outcome`], never a hang; the caller ends in the USB loading mode.
//!
//! A command byte or an address byte is written as one 32-bit word with a transfer count of one;
//! after the command the FIFO must be empty again: if the controller kept the word's other three
//! bytes they would be sent as the next cycles and fill the FIFO, so the read stops there
//! ([`crate::boot::outcome::FIFO_KEPT`]).
//!
//! Before each potentially stalling access the reader marks the address in the trail
//! ([`Regs::mark`], [`crate::trail`]): a stall leaves the register it stopped at.

use crate::page::RAW;
use crate::regs;

pub const CTRL0_RUN: u32 = 1 << 29;
pub const CTRL0_LOCK_CS: u32 = 1 << 27;
pub const CTRL0_WRITE: u32 = 0 << 24;
pub const CTRL0_READ: u32 = 1 << 24;
pub const CTRL0_WAIT_READY: u32 = 3 << 24;
pub const CTRL0_WORD8: u32 = 1 << 23;
pub const CTRL0_CLE: u32 = 1 << 17;
pub const CTRL0_ALE: u32 = 2 << 17;
/// 1 = the NAND's write-protect pin released.
pub const CTRL1_DEV_RESET: u32 = 1 << 3;
pub const ECCCTRL_ENABLE: u32 = 1 << 12;
pub const STAT_FIFO_FULL: u32 = 1 << 1;
pub const STAT_FIFO_EMPTY: u32 = 1 << 2;
pub const STAT_READY_CS0: u32 = 1 << 24;
/// The mxs blocks' soft reset and clock gate (CTRL0 of the GPMI, CTRL of the BCH, CTRL0 of the
/// APBH-DMA).
pub const SFTRST: u32 = 1 << 31;
pub const CLKGATE: u32 = 1 << 30;

/// Polls of a register before a wait gives up (each read answers at once: ~1 ms or more).
pub const TIMEOUT: u32 = 200_000;

/// The only NAND commands the reader can send.
#[derive(Clone, Copy)]
pub enum NandCmd {
    Read0 = regs::NAND_READ0 as isize,
    ReadStart = regs::NAND_READSTART as isize,
}

/// The GPMI registers the reader writes (the firmware maps each to its `Reg`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    Ctrl0,
    Ctrl1Set,
    Ctrl1Clr,
    EccctrlSet,
    EccctrlClr,
    /// The data register: command and address bytes only ([`Gpmi::cycle`]).
    Data,
}

impl W {
    /// Its address (the trail's mark).
    pub fn addr(self) -> u32 {
        match self {
            W::Ctrl0 => regs::GPMI_CTRL0,
            W::Ctrl1Set => regs::GPMI_CTRL1_SET,
            W::Ctrl1Clr => regs::GPMI_CTRL1_CLR,
            W::EccctrlSet => regs::GPMI_ECCCTRL_SET,
            W::EccctrlClr => regs::GPMI_ECCCTRL_CLR,
            W::Data => regs::GPMI_DATA,
        }
    }
}

/// The registers, as the firmware gives them.
pub trait Regs {
    /// Reads a register (the GPMI's, or the CCM's clock gates).
    fn rd(&mut self, addr: u32) -> u32;
    /// Writes a GPMI register.
    fn wr(&mut self, w: W, v: u32);
    /// The trail: `v` is what the reader is about to access ([`crate::trail`]).
    fn mark(&mut self, _v: u32) {}
    /// The trail: the bytes of the page that came so far.
    fn progress(&mut self, _bytes: u32) {}
}

/// Whether the GPMI's clocks (CCGR4 CG12..15) and its bus's, the APBH-DMA's (CCGR0 CG2), are on:
/// only then is any GPMI register read.
pub fn clocked<R: Regs>(r: &mut R) -> bool {
    let g = r.rd(regs::CCM_CCGR4) >> 24;
    (0..4).all(|k| (g >> (2 * k)) & 3 != 0) && r.rd(regs::CCM_CCGR0) & regs::CCGR0_APBHDMA != 0
}

/// Whether the GPMI is clocked and out of reset (CTRL0 read first, the rest only then).
pub fn running<R: Regs>(r: &mut R) -> bool {
    clocked(r) && {
        r.mark(regs::GPMI_CTRL0);
        r.rd(regs::GPMI_CTRL0) & (SFTRST | CLKGATE) == 0
    }
}

/// A bounded wait until `addr & mask == want`.
fn wait<R: Regs>(r: &mut R, addr: u32, mask: u32, want: u32) -> bool {
    r.mark(addr);
    (0..TIMEOUT).any(|_| r.rd(addr) & mask == want)
}

/// The NAND, read raw through the GPMI by programmed I/O: READ0, five address cycles,
/// READSTART, wait for ready, read 2112 bytes. Opened by [`Gpmi::open`] (the controller running),
/// which asserts the write-protect pin and turns the BCH engine off; [`Gpmi::end`] puts CTRL1's
/// DEV_RESET and ECCCTRL's enable back as found.
pub struct Gpmi<R: Regs> {
    pub regs: R,
    ctrl1: u32,
    eccctrl: u32,
    /// Why the last read failed (`boot::outcome`), and GPMI_STAT then.
    fault: u32,
    pub stat: u32,
    /// Bytes the last read got from the data register before it stopped.
    pub got: u32,
}

impl<R: Regs> Gpmi<R> {
    /// The controller as the ROM's NAND boot left it (running: [`running`]), else `Err(0x20)`;
    /// `Err(0x28)` if a transfer is still running.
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
        // The write-protect pin asserted while the loader reads; the BCH engine off (raw).
        regs.wr(W::Ctrl1Clr, CTRL1_DEV_RESET);
        regs.wr(W::EccctrlClr, ECCCTRL_ENABLE);
        Ok(Gpmi { regs, ctrl1, eccctrl, fault: 0, stat: 0, got: 0 })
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
        if self.eccctrl & ECCCTRL_ENABLE != 0 {
            self.regs.wr(W::EccctrlSet, ECCCTRL_ENABLE);
        }
    }

    /// One command or address cycle (`ale`: an address byte, else a command byte): the transfer
    /// started, the byte written once the FIFO has room, the transfer ended, the FIFO empty again.
    /// The only writes of the data register.
    fn cycle(&mut self, ale: bool, byte: u32) -> u32 {
        use crate::boot::outcome;
        let to = if ale { CTRL0_ALE } else { CTRL0_CLE };
        self.regs.wr(W::Ctrl0, CTRL0_RUN | CTRL0_LOCK_CS | CTRL0_WORD8 | to | CTRL0_WRITE | 1);
        if !wait(&mut self.regs, regs::GPMI_STAT, STAT_FIFO_FULL, 0) {
            return outcome::BUSY;
        }
        self.regs.wr(W::Data, byte);
        if !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            return outcome::BUSY;
        }
        if self.regs.rd(regs::GPMI_STAT) & STAT_FIFO_EMPTY == 0 {
            return outcome::FIFO_KEPT;
        }
        0
    }

    fn cmd(&mut self, c: NandCmd) -> u32 {
        self.cycle(false, c as u32)
    }

    /// One raw page; 0, or why not (`boot::outcome`).
    fn read_page(&mut self, page: u32, raw: &mut [u8; RAW]) -> u32 {
        use crate::boot::outcome;
        self.got = 0;
        self.regs.mark(crate::trail::PAGE_TAG | page);
        self.regs.progress(0);
        // The clocks again (HP's DCD, run between two pages, writes the CCM), then the controller
        // idle with an empty FIFO.
        if !clocked(&mut self.regs) || !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            return outcome::BUSY;
        }
        if self.regs.rd(regs::GPMI_STAT) & STAT_FIFO_EMPTY == 0 {
            return outcome::FIFO_KEPT;
        }
        // READ0, column 0 (2 cycles), row (3 cycles), READSTART.
        let mut o = self.cmd(NandCmd::Read0);
        for b in [0, 0, page, page >> 8, page >> 16] {
            if o == 0 {
                o = self.cycle(true, b & 0xff);
            }
        }
        if o == 0 {
            o = self.cmd(NandCmd::ReadStart);
        }
        if o != 0 {
            return o;
        }
        crate::gpmi::pause(200); // tWB: the chip goes busy
        self.regs.wr(W::Ctrl0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_WAIT_READY);
        if !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0)
            || !wait(&mut self.regs, regs::GPMI_STAT, STAT_READY_CS0, STAT_READY_CS0)
        {
            return outcome::NOT_READY;
        }
        self.regs.wr(W::Ctrl0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_READ | RAW as u32);
        let mut i = 0;
        while i < RAW {
            // The only reads of the data register: each after STAT said the FIFO holds data.
            if !wait(&mut self.regs, regs::GPMI_STAT, STAT_FIFO_EMPTY, 0) {
                self.got = i as u32;
                return outcome::NO_DATA;
            }
            self.regs.mark(regs::GPMI_DATA);
            let w = self.regs.rd(regs::GPMI_DATA);
            raw[i..i + 4].copy_from_slice(&w.to_le_bytes());
            i += 4;
            self.regs.progress(i as u32);
        }
        self.got = i as u32;
        if wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {
            0
        } else {
            outcome::BUSY_AFTER
        }
    }
}

/// A pause of about `n` loop turns (tWB; the host tests do not wait).
#[inline(never)]
pub fn pause(n: u32) {
    for _ in 0..n {
        core::hint::spin_loop();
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

#[cfg(test)]
mod tests {
    //! A simulated GPMI: the reader's every access is checked against what would stall a real
    //! controller (the test panics: "STALL"), and its waits are bounded whatever the controller
    //! does.
    use super::*;
    use crate::boot::{outcome, Nand};
    use std::collections::VecDeque;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Fault {
        None,
        /// The clock gates off.
        Gated,
        /// CTRL0 held in reset.
        InReset,
        /// RUN never clears for a write (a command never ends).
        WriteStuck,
        /// The FIFO reads full for ever.
        FifoFull,
        /// Each 32-bit write puts four bytes in the FIFO; one is sent, three stay.
        KeepsBytes,
        /// The chip never ready.
        NeverReady,
        /// No byte ever comes for a read; RUN stays set.
        NoData,
        /// Half the page comes, then nothing.
        HalfPage,
        /// HP's DCD gated the clocks after the first page.
        GatedAfterFirst,
    }

    struct Sim {
        fault: Fault,
        gated: bool,
        run: bool,
        mode: u32,
        count: u32,
        fifo: VecDeque<u8>,
        sent: Vec<(bool, u8)>,
        page: Vec<u8>,
        at: usize,
        reads: usize,
        accesses: usize,
        pages_read: usize,
        marks: Vec<u32>,
        ctrl1: u32,
        eccctrl: u32,
        last_ctrl0: u32,
    }

    impl Sim {
        fn new(fault: Fault) -> Sim {
            Sim {
                fault,
                gated: fault == Fault::Gated,
                run: false,
                mode: 0,
                count: 0,
                fifo: VecDeque::new(),
                sent: Vec::new(),
                page: (0..RAW).map(|i| (i * 7 + 3) as u8).collect(),
                at: 0,
                reads: 0,
                accesses: 0,
                pages_read: 0,
                marks: Vec::new(),
                ctrl1: CTRL1_DEV_RESET | 4,
                eccctrl: ECCCTRL_ENABLE,
                last_ctrl0: 0,
            }
        }

        fn gpmi(&self, addr: u32) -> bool {
            (regs::GPMI..regs::GPMI + 0x2000).contains(&addr)
        }

        fn check(&mut self, addr: u32) {
            self.accesses += 1;
            assert!(self.accesses < 20_000_000, "unbounded");
            if self.gpmi(addr) {
                assert!(!self.gated, "STALL: a GPMI access ({addr:#x}) with its clocks gated");
                assert!(
                    self.fault != Fault::InReset || addr == regs::GPMI_CTRL0,
                    "STALL: a GPMI register ({addr:#x}) read while the block is in reset"
                );
            }
        }

        /// The controller's progress between two accesses.
        fn step(&mut self) {
            if !self.run {
                return;
            }
            match self.mode {
                0 => {
                    // A write: one byte taken per word while the count lasts.
                    if self.fault != Fault::WriteStuck {
                        while self.count > 0 {
                            let Some(b) = self.fifo.pop_front() else { break };
                            self.sent.push((self.ale(), b));
                            self.count -= 1;
                        }
                        if self.count == 0 {
                            self.run = false;
                            if self.fault != Fault::KeepsBytes {
                                self.fifo.clear();
                            }
                        }
                    }
                }
                3 => self.run = false,
                1 => {
                    let stop = match self.fault {
                        Fault::NoData => 0,
                        Fault::HalfPage => RAW / 2,
                        _ => RAW,
                    };
                    while self.fifo.len() < 64 && self.at < stop {
                        self.fifo.push_back(self.page[self.at]);
                        self.at += 1;
                    }
                    if self.at == RAW && self.fifo.is_empty() {
                        self.run = false;
                        self.pages_read += 1;
                        if self.fault == Fault::GatedAfterFirst {
                            self.gated = true;
                        }
                    }
                }
                _ => {}
            }
        }

        fn ale(&self) -> bool {
            self.last_ctrl0 & CTRL0_ALE != 0
        }
    }

    impl Regs for Sim {
        fn rd(&mut self, addr: u32) -> u32 {
            self.check(addr);
            self.step();
            let s = self;
            match addr {
                regs::CCM_CCGR4 => {
                    if s.gated {
                        0
                    } else {
                        0xffff_ffff
                    }
                }
                regs::CCM_CCGR0 => {
                    if s.gated {
                        0
                    } else {
                        0xffff_ffff
                    }
                }
                regs::GPMI_CTRL0 => {
                    (if s.fault == Fault::InReset { SFTRST | CLKGATE } else { 0 }) | if s.run { CTRL0_RUN } else { 0 }
                }
                regs::GPMI_CTRL1 => s.ctrl1,
                regs::GPMI_ECCCTRL => s.eccctrl,
                regs::GPMI_STAT => {
                    let full = s.fault == Fault::FifoFull || s.fifo.len() >= 64;
                    let ready = s.fault != Fault::NeverReady;
                    1 | if full { STAT_FIFO_FULL } else { 0 }
                        | if s.fifo.is_empty() { STAT_FIFO_EMPTY } else { 0 }
                        | if ready { STAT_READY_CS0 } else { 0 }
                }
                regs::GPMI_DATA => {
                    assert!(!s.fifo.is_empty(), "STALL: GPMI_DATA read with the FIFO empty");
                    let mut w = 0u32;
                    for k in 0..4 {
                        w |= u32::from(s.fifo.pop_front().unwrap_or(0)) << (8 * k);
                    }
                    s.reads += 1;
                    w
                }
                _ => panic!("read of {addr:#x}"),
            }
        }

        fn wr(&mut self, w: W, v: u32) {
            self.check(w.addr());
            let s = &mut *self;
            match w {
                W::Ctrl0 => {
                    assert!(!s.run, "CTRL0 written during a transfer");
                    s.last_ctrl0 = v;
                    s.mode = (v >> 24) & 3;
                    s.count = v & 0xffff;
                    s.run = v & CTRL0_RUN != 0;
                    if s.mode == 1 {
                        s.at = 0;
                    }
                }
                W::Data => {
                    assert!(
                        s.fifo.len() + 4 <= 64 && s.fault != Fault::FifoFull,
                        "STALL: GPMI_DATA write with the FIFO full"
                    );
                    assert!(s.run && s.mode == 0, "a data write outside a write command");
                    for k in 0..4 {
                        s.fifo.push_back((v >> (8 * k)) as u8);
                    }
                }
                W::Ctrl1Set => s.ctrl1 |= v,
                W::Ctrl1Clr => s.ctrl1 &= !v,
                W::EccctrlSet => s.eccctrl |= v,
                W::EccctrlClr => s.eccctrl &= !v,
            }
            self.step();
        }

        fn mark(&mut self, v: u32) {
            self.marks.push(v);
        }
    }

    fn open(f: Fault) -> Result<Gpmi<Sim>, u32> {
        Gpmi::open(Sim::new(f))
    }

    #[test]
    fn a_page_is_read_and_the_cycles_are_read0_the_address_and_readstart() {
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
        assert_eq!(g.got, RAW as u32);
        // The trail: the page, then each register before it is accessed; the data register last.
        assert!(g.regs.marks.contains(&(crate::trail::PAGE_TAG | 0x01_2345)));
        assert_eq!(g.regs.marks.iter().rev().find(|m| **m == regs::GPMI_DATA), Some(&regs::GPMI_DATA));
        g.end();
        assert_ne!(g.regs.ctrl1 & CTRL1_DEV_RESET, 0, "put back as found");
        assert_ne!(g.regs.eccctrl & ECCCTRL_ENABLE, 0);
    }

    #[test]
    fn a_controller_that_misbehaves_gives_an_outcome_never_a_stall() {
        assert_eq!(open(Fault::Gated).err(), Some(0x20), "nothing of the GPMI touched");
        assert_eq!(open(Fault::InReset).err(), Some(0x20), "only CTRL0 read");
        for (f, want) in [
            (Fault::WriteStuck, outcome::BUSY),
            (Fault::FifoFull, outcome::BUSY),
            (Fault::KeepsBytes, outcome::FIFO_KEPT),
            (Fault::NeverReady, outcome::NOT_READY),
            (Fault::NoData, outcome::NO_DATA),
            (Fault::HalfPage, outcome::NO_DATA),
        ] {
            let mut g = open(f).unwrap();
            let mut raw = [0u8; RAW];
            assert!(!g.read_raw(64, &mut raw), "{f:?}");
            assert_eq!(g.fault(), want, "{f:?}");
            if f == Fault::HalfPage {
                assert_eq!(g.got, RAW as u32 / 2);
            }
            // A second read after a stuck one: again an outcome, no stall (RUN may still be set).
            assert!(!g.read_raw(65, &mut raw), "{f:?}");
            g.end();
        }
        // The clocks gone between two pages (HP's DCD): the next page is refused before any GPMI
        // access, and end() touches nothing.
        let mut g = open(Fault::GatedAfterFirst).unwrap();
        let mut raw = [0u8; RAW];
        assert!(g.read_raw(1, &mut raw));
        assert!(!g.read_raw(2, &mut raw));
        assert_eq!(g.fault(), outcome::BUSY);
        g.end();
    }
}
