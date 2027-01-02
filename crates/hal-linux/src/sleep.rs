//! Off (Shift+On, the idle timer; ADR-0003): suspend to RAM, and what decides at each wake-up
//! whether to wake, to sleep again or to power off for real (the battery guard). Plain logic,
//! tested on the host; the device side (`Device` in the crate root) writes `/sys/power/state`
//! and the RTC's `wakealarm`.
//!
//! An Off sleeps until the On key, the only wake source by default (the keypad too with
//! `PRISME_WAKE=keys`). While it sleeps the RTC (the SNVS's) wakes it every [`Guard::check`],
//! screen dark, to look at the battery: at or under [`Guard::low_battery`], or after
//! [`Guard::max`] asleep in all, the calculator powers off for real (`pr1sme-poweroff`), so a
//! forgotten calculator does not drain its cell. Never while the USB cable is in (charging,
//! full, or the system simply running from USB): nothing drains then, and a power-off would
//! stop nothing but the charge display; the checks go on hourly and the limits apply again
//! once the cable is out. The alarm is always cleared before a power-off: the SNVS alarm can
//! also turn a powered-off i.MX6 back on.

use core::time::Duration;

use prisme_hal::{Battery, Event, Key, TouchPhase};

/// Never set the RTC alarm closer than this (a wake-up costs about a second of full power).
pub const MIN_ALARM: Duration = Duration::from_secs(60);

/// A wake-up this close to the alarm (or later) with no key pressed is the alarm's.
pub const ALARM_SLACK: Duration = Duration::from_secs(2);

/// After a wake-up, keys pressed for this long (milliseconds) are the one that woke the
/// calculator, not typing: they do nothing (their releases neither).
pub const WAKE_MUTE_MS: u64 = 400;

/// When an Off powers off for real ([`Off::woke`]). Configured by `PRISME_OFF_MAX`,
/// `PRISME_OFF_CHECK` and `PRISME_LOW_BATTERY` (`Config::from_vars`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guard {
    /// Asleep this long in one Off: a real power-off at the next check. `None`: never.
    pub max: Option<Duration>,
    /// How often a sleeping Off wakes (RTC alarm, screen dark) to look at the battery.
    pub check: Duration,
    /// At or under this charge, on battery, a check powers off. 0: never.
    pub low_battery: u8,
}

impl Default for Guard {
    /// Three days asleep, a check every hour, 5 %.
    fn default() -> Self {
        Guard { max: Some(Duration::from_secs(72 * 3600)), check: Duration::from_secs(3600), low_battery: 5 }
    }
}

/// What woke the calculator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// The user (the On key, a key, anything that is not the alarm): the screen comes on.
    User,
    /// The RTC alarm: a battery check, screen dark.
    Alarm,
}

/// What woke the calculator, from how long it slept: the alarm's time (`alarm`, `None`: no
/// alarm set) reached with no key pressed is the alarm; anything else is the user. A quick tap
/// on On can wake the chip and still give no key event (the power key driver reads the button
/// once its debounce is over), so "no key" alone proves nothing: the time decides.
pub fn classify(slept: Duration, alarm: Option<Duration>, pressed: bool) -> Wake {
    match alarm {
        Some(a) if !pressed && slept + ALARM_SLACK >= a => Wake::Alarm,
        _ => Wake::User,
    }
}

/// What to do after a wake-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Screen on, back to work.
    Wake,
    /// A check found nothing wrong: suspend again, screen dark.
    Sleep,
    /// Power off for real (`pr1sme-poweroff`).
    PowerOff(Why),
}

/// Why an Off powers off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Asleep this long ([`Guard::max`] reached).
    Long(Duration),
    /// The battery at this charge ([`Guard::low_battery`]), on battery.
    LowBattery(u8),
}

/// One Off, from Shift+On to the wake-up that turns the screen on: how long it has slept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Off {
    slept: Duration,
}

impl Off {
    /// Time asleep so far.
    pub fn slept(&self) -> Duration {
        self.slept
    }

    /// The RTC alarm for the next sleep, from now: the next battery check (when the battery can
    /// be read) or the end of [`Guard::max`], whichever comes first; never under
    /// [`MIN_ALARM`]. Past the end (the cable was in at that check) the hourly checks go on.
    /// `None`: no alarm (no RTC, or nothing to check).
    pub fn alarm(&self, g: &Guard, rtc: bool, battery: bool) -> Option<Duration> {
        if !rtc {
            return None;
        }
        let past_max = g.max.is_some_and(|m| self.slept + ALARM_SLACK >= m);
        let to_max = g.max.map(|m| m.saturating_sub(self.slept)).filter(|_| !(past_max && battery));
        let check = (battery && (g.low_battery > 0 || past_max)).then_some(g.check);
        let next = match (to_max, check) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, None) => a,
            (None, b) => b,
        };
        next.map(|d| d.max(MIN_ALARM))
    }

    /// A wake-up after `slept`: count it, then decide. `battery` is read only for an alarm; on
    /// USB power (the cable in, charging or not) it sleeps again whatever the limits.
    pub fn woke(&mut self, g: &Guard, slept: Duration, wake: Wake, battery: Option<Battery>) -> Next {
        self.slept += slept;
        if wake == Wake::User {
            return Next::Wake;
        }
        if battery.is_some_and(|b| b.plugged || b.charging) {
            return Next::Sleep;
        }
        if g.max.is_some_and(|m| self.slept + ALARM_SLACK >= m) {
            return Next::PowerOff(Why::Long(self.slept));
        }
        match battery {
            Some(b) if g.low_battery > 0 && b.percent <= g.low_battery => Next::PowerOff(Why::LowBattery(b.percent)),
            _ => Next::Sleep,
        }
    }
}

/// After a wake-up: the key that woke the calculator does nothing, as on HP OS (it is pressed to
/// turn it on, not to type). Keys pressed within [`WAKE_MUTE_MS`] are dropped with their
/// releases (even late ones: the On key held for a second), and so is a touch that starts then,
/// up to its lift (its Up would tap whatever is under the finger).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WakeMute {
    until: Option<u64>,
    held: alloc::vec::Vec<Key>,
    touch: bool,
    pressed: bool,
}

impl WakeMute {
    /// Woken at `now_ms` (any steady clock, in milliseconds).
    pub fn start(&mut self, now_ms: u64) {
        self.until = Some(now_ms + WAKE_MUTE_MS);
        self.pressed = false;
    }

    /// Whether `e`, read at `now_ms`, goes on to the launcher.
    pub fn keep(&mut self, e: &Event, now_ms: u64) -> bool {
        let within = self.until.is_some_and(|u| now_ms < u);
        if !within {
            self.until = None;
        }
        match *e {
            // A held key's repeats are dropped too, until its release.
            Event::Key { key, pressed: true } if within || self.held.contains(&key) => {
                if !self.held.contains(&key) {
                    self.held.push(key);
                }
                self.pressed = true;
                false
            }
            Event::Key { key, pressed: false } if self.held.contains(&key) => {
                self.held.retain(|k| *k != key);
                false
            }
            Event::Char(_) if within => {
                self.pressed = true;
                false
            }
            Event::Touch { phase: TouchPhase::Down, .. } if within => {
                self.touch = true;
                self.pressed = true;
                false
            }
            Event::Touch { phase, .. } if self.touch => {
                self.touch = phase != TouchPhase::Up;
                false
            }
            _ => true,
        }
    }

    /// A key or a touch was dropped since [`WakeMute::start`]: the user woke the calculator.
    pub fn pressed(&self) -> bool {
        self.pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: u64 = 3600;
    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    fn bat(percent: u8, charging: bool) -> Option<Battery> {
        Some(Battery { percent, charging, plugged: charging, full: false })
    }

    #[test]
    fn the_alarm_is_the_next_check_or_the_end() {
        let g = Guard::default();
        let mut off = Off::default();
        assert_eq!(off.alarm(&g, true, true), Some(s(H)), "the hourly battery check");
        assert_eq!(off.alarm(&g, true, false), Some(s(72 * H)), "no battery readout: only the end");
        assert_eq!(off.alarm(&g, false, true), None, "no RTC: no alarm");
        off.slept = s(71 * H + 1800);
        assert_eq!(off.alarm(&g, true, true), Some(s(1800)), "the end comes before the check");
        off.slept = s(72 * H - 10);
        assert_eq!(off.alarm(&g, true, true), Some(MIN_ALARM), "never closer than a minute");
        let never = Guard { max: None, low_battery: 0, ..g };
        assert_eq!(Off::default().alarm(&never, true, true), None, "nothing to check");
        let no_low = Guard { low_battery: 0, ..g };
        assert_eq!(Off::default().alarm(&no_low, true, true), Some(s(72 * H)));
    }

    #[test]
    fn the_time_tells_the_alarm_from_the_user() {
        let a = Some(s(H));
        assert_eq!(classify(s(H), a, false), Wake::Alarm);
        assert_eq!(classify(s(H) - ALARM_SLACK, a, false), Wake::Alarm, "the RTC counts whole seconds");
        assert_eq!(classify(s(H + 5), a, false), Wake::Alarm);
        assert_eq!(classify(s(H), a, true), Wake::User, "a key at the alarm's time: the user");
        assert_eq!(classify(s(600), a, false), Wake::User, "a quick tap on On may give no key event");
        assert_eq!(classify(s(10 * H), None, false), Wake::User, "no alarm set");
    }

    #[test]
    fn checks_sleep_again_until_the_battery_is_low() {
        let g = Guard::default();
        let mut off = Off::default();
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(80, false)), Next::Sleep);
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(6, false)), Next::Sleep);
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(5, true)), Next::Sleep, "charging");
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, None), Next::Sleep, "no reading");
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(5, false)), Next::PowerOff(Why::LowBattery(5)));
        assert_eq!(off.slept(), s(5 * H));
        let never = Guard { low_battery: 0, ..g };
        assert_eq!(Off::default().woke(&never, s(H), Wake::Alarm, bat(0, false)), Next::Sleep);
    }

    #[test]
    fn a_long_off_powers_off_and_the_user_always_wakes_it() {
        let g = Guard::default();
        let mut off = Off::default();
        for _ in 0..71 {
            assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(50, false)), Next::Sleep);
        }
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(50, false)), Next::PowerOff(Why::Long(s(72 * H))));
        // The user, even after three days or on an empty battery: the screen comes on.
        let mut off = Off { slept: s(100 * H) };
        assert_eq!(off.woke(&g, s(1), Wake::User, bat(1, false)), Next::Wake);
        let never = Guard { max: None, ..g };
        assert_eq!(Off { slept: s(1000 * H) }.woke(&never, s(H), Wake::Alarm, bat(50, false)), Next::Sleep);
    }

    #[test]
    fn on_usb_power_it_never_powers_off() {
        let g = Guard::default();
        let usb = |percent, full| Some(Battery { percent, charging: false, plugged: true, full });
        let mut off = Off::default();
        for _ in 0..80 {
            assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(50, true)), Next::Sleep, "charging");
        }
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, usb(100, true)), Next::Sleep, "full, still on USB");
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, usb(3, false)), Next::Sleep, "on USB, the charger off");
        // Past the 72 hours with the cable in: hourly checks, not one a minute.
        assert_eq!(off.alarm(&g, true, true), Some(s(H)));
        // The cable out: the limit applies at the next check.
        assert_eq!(off.woke(&g, s(H), Wake::Alarm, bat(90, false)), Next::PowerOff(Why::Long(s(83 * H))));
        // No battery readout past the end: only the end's alarm (at once), as before.
        assert_eq!(Off { slept: s(72 * H) }.alarm(&g, true, false), Some(MIN_ALARM));
        let no_low = Guard { low_battery: 0, ..g };
        assert_eq!(Off { slept: s(73 * H) }.alarm(&no_low, true, true), Some(s(H)), "still checked past the end");
    }

    #[test]
    fn the_waking_key_does_nothing() {
        let on = |pressed| Event::Key { key: Key::On, pressed };
        let k = |key, pressed| Event::Key { key, pressed };
        let mut m = WakeMute::default();
        assert!(m.keep(&on(true), 0), "not after a wake-up: everything goes on");
        m.start(1000);
        assert!(!m.pressed());
        assert!(!m.keep(&on(true), 1030), "the On press, after the driver's debounce");
        assert!(m.pressed());
        assert!(!m.keep(&on(false), 2500), "its release, however late");
        assert!(m.keep(&k(Key::D5, true), 2600), "then keys type again");
        assert!(m.keep(&k(Key::D5, false), 2700));
        // A held key's repeats and release are dropped after the window too.
        m.start(5000);
        assert!(!m.keep(&k(Key::Enter, true), 5100));
        assert!(!m.keep(&k(Key::Enter, true), 6000), "a repeat");
        assert!(!m.keep(&k(Key::Enter, false), 6100));
        assert!(m.keep(&k(Key::Enter, true), 6200));
        // A release with no press seen (pressed before the Off) goes on: harmless.
        m.start(8000);
        assert!(m.keep(&k(Key::Shift, false), 8010));
        assert!(!m.keep(&Event::Char('a'), 8020));
        assert!(m.keep(&Event::Char('a'), 8400 + 1));
    }

    #[test]
    fn a_waking_touch_is_muted_to_its_lift() {
        let t = |phase| Event::Touch { x: 10, y: 10, phase };
        let mut m = WakeMute::default();
        m.start(0);
        assert!(!m.keep(&t(TouchPhase::Down), 100));
        assert!(!m.keep(&t(TouchPhase::Move), 900));
        assert!(!m.keep(&t(TouchPhase::Up), 1000), "its Up taps nothing");
        assert!(m.pressed());
        assert!(m.keep(&t(TouchPhase::Down), 1100), "the next touch is a tap");
        assert!(m.keep(&t(TouchPhase::Up), 1200));
    }
}
