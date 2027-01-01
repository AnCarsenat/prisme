//! What the machine can say about its power use ([`crate::Platform::power`]): raw, cumulative
//! readings. The launcher samples them every few seconds and works out rates from the
//! differences (`prisme_ui::power`); nothing here is a rate.
//!
//! [`Fake`] models a calculator for the simulator and the tests: a battery draining at a steady
//! rate, a load that comes and goes, a few processes.

use alloc::string::String;
use alloc::vec::Vec;

/// One process's CPU time since it started, in clock ticks (`/proc/<pid>/stat`'s `utime +
/// stime`: the same unit as [`PowerReadout::cpu`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcCpu {
    pub pid: u32,
    /// What to call it: the command name, or the script a Python interpreter runs.
    pub name: String,
    pub ticks: u64,
}

/// What the USB cable is plugged into, as the USB PHY's charger detection (BC1.2) says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UsbSource {
    /// Not known (no cable, or no detection).
    #[default]
    Unknown,
    /// A computer's port (SDP): 500 mA.
    Computer,
    /// A wall charger or a charging port (DCP, CDP, ACA): up to 1.5 A.
    Wall,
}

/// One reading of everything power-related the platform can see. Every counter only grows
/// (until a reboot); a missing part is `None` or empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerReadout {
    /// Milliseconds since boot, counting the time asleep (Linux `CLOCK_BOOTTIME`).
    pub boot_ms: u64,
    /// Of which asleep (Off: suspended to RAM), milliseconds (`CLOCK_BOOTTIME − CLOCK_MONOTONIC`).
    pub asleep_ms: u64,
    /// Battery cell voltage, averaged over a few ADC readings (no fuel gauge on the G2).
    pub millivolts: Option<u32>,
    /// Charge in thousandths of a percent, from the voltage curve (not rounded: 68 250 = 68.25%).
    pub charge_milli: Option<u32>,
    /// A charger says it is charging.
    pub charging: bool,
    /// A charger says the battery is full (charge done, the cable still in).
    pub full: bool,
    /// A charger reports its state at all (so "not charging" on USB means it: the G2's
    /// PF1550 left off, a fault, too hot).
    pub charger: bool,
    /// What the cable is plugged into.
    pub source: UsbSource,
    /// The charge current the charger is set to, mA.
    pub charge_ma: Option<u32>,
    /// The most the charger draws from USB, mA.
    pub input_ma: Option<u32>,
    /// External power is present (the USB cable): `None` when the platform cannot tell.
    pub usb: Option<bool>,
    /// CPU time since boot, clock ticks: (busy, total). Busy is everything but idle and I/O wait.
    pub cpu: Option<(u64, u64)>,
    /// The processes, with their CPU time.
    pub procs: Vec<ProcCpu>,
    /// The ARM core clock, MHz, if readable.
    pub cpu_mhz: Option<u32>,
    /// Interrupts handled since boot (every CPU, every source): each wakes the core.
    pub interrupts: Option<u64>,
}

/// A made-up calculator for the simulator and tests: a battery at `start_milli` draining
/// `drain_milli_per_h` (thousandths of a percent per hour of awake time, and
/// `off_milli_per_h` asleep), a CPU `load_pct` busy, shared out between the processes
/// (by weight), 100 clock ticks a second.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fake {
    pub start_milli: u32,
    pub drain_milli_per_h: u32,
    pub off_milli_per_h: u32,
    pub load_pct: u32,
    pub usb: bool,
    pub procs: Vec<(u32, String, u32)>,
    pub cpu_mhz: u32,
    /// Interrupts per second awake.
    pub irq_per_s: u32,
}

impl Default for Fake {
    fn default() -> Self {
        Fake {
            start_milli: 87_000,
            drain_milli_per_h: 6_000,
            off_milli_per_h: 100,
            load_pct: 8,
            usb: false,
            procs: alloc::vec![(1, "init".into(), 1), (210, "pr1sme".into(), 6), (305, "giac".into(), 1)],
            cpu_mhz: 396,
            irq_per_s: 150,
        }
    }
}

/// Clock ticks a second (Linux `USER_HZ`).
pub const FAKE_HZ: u64 = 100;

impl Fake {
    /// The voltage for a charge, roughly (a straight line 3.3 V .. 4.2 V: good enough to look at).
    pub fn millivolts(charge_milli: u32) -> u32 {
        3300 + charge_milli * 9 / 1000
    }

    /// The reading after `awake_ms` awake and `asleep_ms` asleep since boot.
    pub fn read(&self, awake_ms: u64, asleep_ms: u64) -> PowerReadout {
        let used =
            awake_ms * self.drain_milli_per_h as u64 / 3_600_000 + asleep_ms * self.off_milli_per_h as u64 / 3_600_000;
        let charge = (self.start_milli as u64).saturating_sub(used) as u32;
        let total = awake_ms * FAKE_HZ / 1000;
        let busy = total * self.load_pct.min(100) as u64 / 100;
        let weights: u64 = self.procs.iter().map(|p| p.2 as u64).sum::<u64>().max(1);
        PowerReadout {
            boot_ms: awake_ms + asleep_ms,
            asleep_ms,
            millivolts: Some(Self::millivolts(charge)),
            charge_milli: Some(charge),
            charging: false,
            full: false,
            charger: false,
            source: UsbSource::Unknown,
            charge_ma: None,
            input_ma: None,
            usb: Some(self.usb),
            cpu: Some((busy, total)),
            procs: self
                .procs
                .iter()
                .map(|(pid, name, w)| ProcCpu { pid: *pid, name: name.clone(), ticks: busy * *w as u64 / weights })
                .collect(),
            cpu_mhz: Some(self.cpu_mhz),
            interrupts: Some(awake_ms * self.irq_per_s as u64 / 1000),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_drains_and_counts() {
        let f = Fake::default();
        let a = f.read(0, 0);
        assert_eq!(a.charge_milli, Some(87_000));
        let b = f.read(3_600_000, 0);
        assert_eq!(b.charge_milli, Some(81_000), "6 %/h awake");
        assert_eq!(b.cpu, Some((28_800, 360_000)), "8% busy at 100 Hz");
        assert_eq!(b.procs.iter().map(|p| p.ticks).sum::<u64>(), 28_800);
        let c = f.read(3_600_000, 10 * 3_600_000);
        assert_eq!((c.charge_milli, c.boot_ms, c.asleep_ms), (Some(80_000), 11 * 3_600_000, 10 * 3_600_000));
        assert_eq!(Fake::millivolts(100_000), 4200);
    }
}
