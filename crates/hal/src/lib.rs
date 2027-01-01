//! Hardware-abstraction layer for Pr1sme payloads (ADR-0010).
//!
//! Apps never touch hardware directly. They draw into a [`Framebuffer`] (320×240, RGB565, the
//! G2 panel format) with `embedded-graphics`, and react to [`Event`]s (G2 keys, touch, power
//! button). A [`Platform`] backend provides both: the desktop simulator, the headless test
//! backend, and the real device (`prisme-hal-linux`: `/dev/fb0` + evdev). The same app code
//! runs on all of them.
//!
//! The core is `no_std` + `alloc` so a future bare-metal payload can reuse it.

#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod framebuffer;
mod key;
pub mod power;
pub mod pty;

#[cfg(feature = "std")]
pub mod headless;

pub use framebuffer::{rgb565_to_rgb888, Framebuffer};
pub use key::Key;
pub use power::{PowerReadout, ProcCpu, UsbSource};
pub use pty::{Pty, PtyRead, PtySpawn};

/// Panel width in pixels.
pub const WIDTH: u32 = 320;
/// Panel height in pixels.
pub const HEIGHT: u32 = 240;

/// Phase of a touch contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

/// Something the user did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A key went down or up.
    Key { key: Key, pressed: bool },
    /// A character typed on a keyboard that has letters (the simulator's PC keyboard, a USB or
    /// QEMU keyboard on the device). The host types it with the G2 keys that make it from the
    /// text entry's current Shift and Alpha state, so an Alpha lock stays on
    /// (`prisme_ui::input::keys_for_char`); apps only ever see the keys.
    Char(char),
    /// Soft key `0..=5` pressed from a PC keyboard (Ctrl+1..6), as Shift+Menu then its number
    /// does on the G2. A keyboard of its own, because Shift+Menu pastes in a text entry when the
    /// clipboard holds something (`prisme_ui::clipboard`). The host presses it; apps never see it.
    Softkey(u8),
    /// A touch contact, in panel pixels.
    Touch { x: u16, y: u16, phase: TouchPhase },
    /// Two-finger pinch around (x, y): `scale_milli` is the change in finger distance, 1000 = none,
    /// above 1000 = fingers apart (zoom in). The simulator sends it for the mouse wheel.
    ///
    /// `spread` is how far apart the fingers are now, horizontally and vertically (panel pixels,
    /// `|x1 − x2|`, `|y1 − y2|`); `change` is how much each of those grew (positive) or shrank
    /// since the last step. Both `(0, 0)` when the backend has no fingers (the simulator's wheel):
    /// a pinch with no direction. Apps that need neither match with `..`.
    Pinch { x: u16, y: u16, scale_milli: u16, spread: (u16, u16), change: (i16, i16) },
}

/// Battery state, when the backend knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    /// Charge, 0..=100. An estimate from the cell's voltage on the G2, which reads high while
    /// charging.
    pub percent: u8,
    /// A charger says it is charging.
    pub charging: bool,
    /// External power (the USB cable) is there, charging or not.
    pub plugged: bool,
    /// A charger says the battery is full (charge done, still on USB).
    pub full: bool,
}

impl Battery {
    /// In words: `charging`, `full` (on USB), `on USB` (the cable in, not charging), or
    /// `on battery`.
    pub fn state(&self) -> &'static str {
        match (self.charging, self.full, self.plugged) {
            (true, _, _) => "charging",
            (false, true, _) => "full",
            (false, false, true) => "on USB",
            (false, false, false) => "on battery",
        }
    }
}

/// Wall-clock time from the RTC (local time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub year: u16,
    /// 1..=12
    pub month: u8,
    /// 1..=31
    pub day: u8,
    /// 0..=23
    pub hour: u8,
    /// 0..=59
    pub minute: u8,
}

/// Where this Pr1sme was started from ([`Platform::boot_source`]): it says what the next power-on
/// starts and whether HP OS is there to restart into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BootSource {
    /// Loaded into RAM over USB (the RAM boot): the NAND is untouched, and the next power-on
    /// starts what it holds (HP OS, or Pr1sme if it was installed there).
    Ram,
    /// Started from the NAND (Pr1sme installed in place of HP's firmware, which is erased): the
    /// next power-on starts Pr1sme again; there is no HP OS to restart into.
    Nand,
    /// Not known (QEMU, a board that does not say).
    #[default]
    Unknown,
}

/// What a payload needs from the machine. Implemented by each backend.
pub trait Platform {
    /// The back buffer apps draw into. Shown by [`Platform::present`].
    fn framebuffer(&mut self) -> &mut Framebuffer;

    /// Show the framebuffer on the panel.
    fn present(&mut self);

    /// Wait for the next event, at most `timeout_ms` milliseconds (`None`: wait forever).
    /// Returns `None` on timeout. Backends may also return `None` when they have nothing left
    /// to deliver (headless with an empty script, or a closed simulator window).
    fn next_event(&mut self, timeout_ms: Option<u32>) -> Option<Event>;

    /// Backlight level, 0 (off) ..= 255.
    fn set_backlight(&mut self, level: u8);

    /// "Charge to 90%": the charger stops at a lower voltage (the G2: 4.10 V instead of 4.20 V),
    /// easier on the cell. Platforms without a charger ignore it.
    fn set_charge_to_90(&mut self, _on: bool) {}

    /// Off (Shift+On, the idle timer): suspend to RAM, everything kept (apps, files, exam mode);
    /// returns after the wake-up. This is the calculator's "off" (ADR-0003). A platform that
    /// cannot suspend turns the screen off instead and returns at the next key.
    fn suspend(&mut self);

    /// Screen off (the On key): the backlight off until a key or a touch, the machine running.
    /// The default: [`Platform::suspend`].
    fn screen_off(&mut self) {
        self.suspend()
    }

    /// Turn the machine off for real (Off: Shift+On, after the user confirmed). On a device that
    /// can, this does not return: the power goes. It returns `false` when the machine is still
    /// on (no power-off on this platform, or the request did not cut the power and nothing else
    /// happened); the caller then suspends instead ([`Platform::suspend`]). The
    /// default: no power-off.
    fn power_off(&mut self) -> bool {
        false
    }

    /// Where this Pr1sme was started from. The default: not known.
    fn boot_source(&self) -> BootSource {
        BootSource::Unknown
    }

    /// The apps' files survive a power-off: they are on Pr1sme's storage in the NAND (after a NAND
    /// boot, when it could be mounted), not in RAM. The default: no.
    fn files_kept(&self) -> bool {
        false
    }

    /// Battery state, if known.
    fn battery(&self) -> Option<Battery> {
        None
    }

    /// Everything power-related the backend can read now ([`power`]): battery voltage, CPU and
    /// process times, interrupts, time asleep. Cumulative counters, read every few seconds by
    /// the launcher for Settings > Power. `None` (the default): nothing to read.
    fn power(&self) -> Option<PowerReadout> {
        None
    }

    /// Current local time, if the backend has a clock.
    fn clock(&self) -> Option<Clock> {
        None
    }

    /// Milliseconds since an arbitrary start (boot, the backend's creation), from a steady clock
    /// that never goes back, whatever happens to the wall clock. `None` if the backend has none.
    /// For animations, timers and timeouts; [`Platform::clock`] is the time of day.
    fn millis(&self) -> Option<u64> {
        None
    }

    /// False once the backend has been closed (simulator window shut). Payloads exit their
    /// loop then.
    fn is_open(&self) -> bool {
        true
    }

    /// Starts a real shell on a pseudo-terminal, when the platform can ([`pty`]): the Shell app
    /// is then a terminal. `None` (the default): the Shell app is the built-in shell.
    fn terminal(&self) -> Option<PtySpawn> {
        None
    }
}
