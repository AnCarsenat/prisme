//! The boot menu's way into the ROM's USB loading mode when the USB port is still running: the
//! device detached from the computer first, then the controller and its PHY put back in their
//! reset state, before the warm reset (`hw::usb_mode`).
//!
//! **Why** (the menu's "USB loading mode" that never came back, 2026-12-31). The first stage's
//! USB loading mode (2 held at RESET) always worked: after a power-on RESET the port has never
//! run. The menu's did not, twice, when the menu itself had come over USB (try-loader.sh step 4:
//! the ROM's serial downloader ran it): the computer never saw the ROM's device again, and after
//! a later menu-made USB loading mode a RAM boot failed with `LIBUSB_ERROR_TIMEOUT`/`IO`. The ROM
//! jumps to an image it received with its USB controller still running and attached (the pull-up
//! on, the computer's session open); the watchdog's warm reset is not a power-on, and nothing
//! ended that session: the computer kept talking to a device that had restarted underneath it
//! (a stale address and state) or, the port's reset too short to be seen, never enumerated it
//! again. Linux's `reboot -s`, which works, takes its USB gadget down before the restart.
//!
//! **What**: only if the controller's clock is on and it is running (`USBCMD` RS set: the ROM, or
//! anything else, left it attached), RS cleared (the pull-up off: the computer sees the device
//! leave), [`regs::USB_DETACH_MS`] of nothing, the controller's own reset (`USBCMD` RST, bounded
//! wait), then the PHY's soft reset and clock gate (its reset value). The ROM then starts the port
//! from the state it finds after a power-on, and attaches as a new device. A port that never ran
//! (the menu from the NAND after a power-on RESET, the case that works) is not touched at all.
//!
//! Pure logic over [`Hw`]; the firmware maps [`W`] to its register list, the host tests run it
//! against a simulated port.

use crate::regs;

/// The registers [`detach`] writes (`regs::MENU_WRITTEN`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W {
    Usbcmd,
    PhyCtrlSet,
}

impl W {
    /// Its address.
    pub fn addr(self) -> u32 {
        match self {
            W::Usbcmd => regs::USB_OTG1_USBCMD,
            W::PhyCtrlSet => regs::USBPHY1_CTRL_SET,
        }
    }
}

/// The hardware, as the firmware gives it.
pub trait Hw {
    fn rd(&mut self, addr: u32) -> u32;
    fn wr(&mut self, w: W, v: u32);
    /// A pause of at least `n` milliseconds.
    fn ms(&mut self, n: u32);
}

/// Polls of `USBCMD` RST before the wait gives up (the reset takes microseconds).
pub const TIMEOUT: u32 = 100_000;

/// What [`detach`] found and did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detach {
    /// The controller's clock was off: nothing read or written.
    Unclocked,
    /// Clocked but not running (never attached): nothing written.
    Idle,
    /// Running: detached, reset, the PHY in reset.
    Done,
}

/// The module's notes. Bounded; always completes.
pub fn detach<H: Hw>(h: &mut H) -> Detach {
    if h.rd(regs::CCM_CCGR6) & regs::CCGR6_USBOH3 == 0 {
        return Detach::Unclocked;
    }
    let cmd = h.rd(regs::USB_OTG1_USBCMD);
    if cmd & regs::USBCMD_RS == 0 {
        return Detach::Idle;
    }
    // 1. Detached: the pull-up off, long enough for the computer to end the session.
    h.wr(W::Usbcmd, cmd & !regs::USBCMD_RS);
    h.ms(regs::USB_DETACH_MS);
    // 2. The controller's reset (RST clears itself when done).
    h.wr(W::Usbcmd, (cmd & !regs::USBCMD_RS) | regs::USBCMD_RST);
    let _ = (0..TIMEOUT).any(|_| h.rd(regs::USB_OTG1_USBCMD) & regs::USBCMD_RST == 0);
    // 3. The PHY: its soft reset, then its clock gated (its reset value).
    h.wr(W::PhyCtrlSet, regs::USBPHY_CTRL_SFTRST);
    h.wr(W::PhyCtrlSet, regs::USBPHY_CTRL_CLKGATE);
    Detach::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Port {
        r: HashMap<u32, u32>,
        log: Vec<String>,
        /// Polls before RST clears itself (`u32::MAX`: never).
        rst_polls: u32,
    }

    impl Hw for Port {
        fn rd(&mut self, addr: u32) -> u32 {
            if addr == regs::USB_OTG1_USBCMD {
                let v = self.r.get(&addr).copied().unwrap_or(0);
                if v & regs::USBCMD_RST != 0 {
                    if self.rst_polls == 0 {
                        // The controller's reset: USBCMD back to its reset value (RS clear).
                        self.r.insert(addr, 0x0008_0000);
                    } else {
                        self.rst_polls = self.rst_polls.saturating_sub(1);
                    }
                }
            }
            self.r.get(&addr).copied().unwrap_or(0)
        }
        fn wr(&mut self, w: W, v: u32) {
            self.log.push(format!("{w:?}={v:#x}"));
            match w {
                W::Usbcmd => {
                    self.r.insert(w.addr(), v);
                }
                W::PhyCtrlSet => *self.r.entry(regs::USBPHY1_CTRL_SET - 4).or_default() |= v,
            }
        }
        fn ms(&mut self, n: u32) {
            self.log.push(format!("ms {n}"));
        }
    }

    fn port(ccgr6: u32, usbcmd: u32) -> Port {
        let mut p = Port::default();
        p.r.insert(regs::CCM_CCGR6, ccgr6);
        p.r.insert(regs::USB_OTG1_USBCMD, usbcmd);
        p
    }

    #[test]
    fn a_running_port_is_detached_for_long_then_reset_with_its_phy() {
        let mut p = port(0xffff_ffff, 0x0008_0001);
        assert_eq!(detach(&mut p), Detach::Done);
        assert_eq!(
            p.log,
            [
                "Usbcmd=0x80000".to_string(),
                format!("ms {}", regs::USB_DETACH_MS),
                "Usbcmd=0x80002".to_string(),
                "PhyCtrlSet=0x80000000".to_string(),
                "PhyCtrlSet=0x40000000".to_string(),
            ]
        );
        assert_eq!(p.r[&(regs::USBPHY1_CTRL_SET - 4)], 0xC000_0000, "the PHY's reset value (SFTRST, CLKGATE)");
        assert_eq!(p.r[&regs::USB_OTG1_USBCMD] & regs::USBCMD_RS, 0);
    }

    #[test]
    fn a_port_that_never_ran_is_not_touched() {
        // The clock gate off: not even USBCMD is read (an unclocked block).
        let mut p = port(0xffff_fffc, 0x0008_0001);
        assert_eq!(detach(&mut p), Detach::Unclocked);
        assert!(p.log.is_empty());
        // Clocked but stopped (the menu from the NAND after a power-on RESET).
        let mut p = port(0xffff_ffff, 0x0008_0000);
        assert_eq!(detach(&mut p), Detach::Idle);
        assert!(p.log.is_empty());
    }

    #[test]
    fn a_reset_that_never_ends_still_ends_the_detach() {
        let mut p = port(0x3, 0x1);
        p.rst_polls = u32::MAX;
        assert_eq!(detach(&mut p), Detach::Done);
        assert_eq!(p.log.iter().filter(|l| l.starts_with("PhyCtrlSet")).count(), 2);
    }
}
