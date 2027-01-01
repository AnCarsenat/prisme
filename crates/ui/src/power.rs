//! Power use, for Settings > Power and the top bar's high-power mark.
//!
//! The launcher reads [`prisme_hal::Platform::power`] every [`SAMPLE_EVERY_MS`] (and just before
//! and after an Off) and gives each reading to [`Monitor::sample`]. The monitor keeps the
//! differences between readings:
//!
//! - **CPU**: busy share of the last interval, and the processes that used it ([`Monitor::top`]).
//! - **Awake drain**: the G2 has no fuel gauge, only a noisy battery voltage turned into a charge
//!   by a curve. The charge of every reading of the last [`WINDOW_MS`] of awake time is kept,
//!   and the drain is the slope of a least-squares line through them ([`Monitor::awake`]). An
//!   Off, or a time on USB power, splits the readings into segments, each with its own line
//!   (they share the slope): the jump across a sleep or a charge is not drain. It needs
//!   [`MIN_SPAN_MS`] of awake readings first; on USB power there is none.
//! - **Off drain**: the charge before and after each Off of at least [`MIN_SLEEP_MS`], over the
//!   time asleep ([`Monitor::off`]); the last [`SLEEPS_KEPT`] Offs are saved in [`FILE`] so the
//!   estimate survives a restart. Needs [`MIN_OFF_MS`] asleep in all. A rested battery reads a
//!   little higher than one under load, so this errs low.
//!
//! **Warnings** ([`Monitor::warning`], the top bar's lightning mark):
//! - the CPU at least [`CPU_HIGH_PCT`]% busy for [`CPU_HIGH_MS`] while no key was pressed (a
//!   script or an app in a busy loop: the Power tab names it);
//! - the awake drain at least [`DRAIN_HIGH_MILLI_PER_H`] (thousandths of a percent an hour:
//!   the battery empty in under 5 hours). Provisional thresholds, to check on a G2.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use prisme_hal::{PowerReadout, UsbSource};

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;

/// How often the launcher reads the platform's power readout.
pub const SAMPLE_EVERY_MS: u64 = 10_000;
/// The awake readings kept for the drain estimate.
pub const WINDOW_MS: u64 = 2 * HOUR;
/// Awake readings needed (spanned, all segments together) before there is a drain estimate.
pub const MIN_SPAN_MS: u64 = 10 * MIN;
/// And at least this many of them.
pub const MIN_POINTS: usize = 20;
/// Shorter Offs are not counted in the Off drain (too little change to see).
pub const MIN_SLEEP_MS: u64 = 10 * MIN;
/// Time asleep needed, all saved Offs together, before there is an Off drain estimate.
pub const MIN_OFF_MS: u64 = 3 * HOUR;
/// Offs saved for the Off drain.
pub const SLEEPS_KEPT: usize = 32;
/// CPU busy share (%) that counts as high...
pub const CPU_HIGH_PCT: u32 = 50;
/// ...when it lasts this long, with no key pressed meanwhile.
pub const CPU_HIGH_MS: u64 = 2 * MIN;
/// Awake drain (thousandths of a percent an hour) that counts as high: 20 %/h.
pub const DRAIN_HIGH_MILLI_PER_H: i64 = 20_000;
/// The charging readings kept for the time-to-full estimate (boot time, asleep included).
pub const CHARGE_WINDOW_MS: u64 = 30 * MIN;
/// Charging readings needed (spanned) before there is a time-to-full estimate.
pub const CHARGE_MIN_SPAN_MS: u64 = 10 * MIN;
/// Processes listed in the Power tab.
pub const TOP: usize = 3;
/// Where the Offs are saved, on the apps' file system (outside the home folder: exam mode's
/// file handling never touches it).
pub const FILE: &str = "/var/power";
const HEADER: &str = "pr1sme-power 1";

/// One Off: how much charge it took (thousandths of a percent; negative when the rested battery
/// read higher) over how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sleep {
    pub drop_milli: i32,
    pub asleep_s: u32,
}

/// A process and its CPU share over the last interval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Busy {
    pub pid: u32,
    pub name: String,
    pub pct: u32,
}

/// A drain estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    /// Not enough data yet: how much there is, and how much is needed (milliseconds).
    Gathering { have_ms: u64, need_ms: u64 },
    /// On USB power or charging: no estimate.
    External,
    /// Thousandths of a percent an hour (never negative).
    Drain { milli_per_h: i64 },
}

/// The time to full while charging ([`Monitor::time_to_full`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Full {
    /// Not enough charging readings yet: spanned, needed (milliseconds).
    Measuring { have_ms: u64, need_ms: u64 },
    /// The charge does not rise (the last, constant-voltage stage, or the calculator drawing
    /// about what the charger gives).
    Flat,
    /// Minutes, at the recent rise.
    Minutes(u32),
}

/// Why the top bar shows the high-power mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// The CPU busy for [`CPU_HIGH_MS`] with no key pressed, mostly for `by`.
    Cpu { pct: u32, by: Option<String> },
    /// The awake drain is high.
    Drain { milli_per_h: i64 },
}

/// Where the power comes from, for Settings > Power: the USB cable (charging, the battery full,
/// or the charger not charging: left off, a fault, too hot) or the battery.
pub fn power_from(m: &Monitor) -> &'static str {
    match (m.charging, m.full, m.usb) {
        (true, _, _) => "USB, charging",
        (false, true, _) => "USB, full",
        (false, false, Some(true)) if m.charger => "USB, not charging",
        (false, false, Some(true)) => "USB",
        (false, false, Some(false)) => "battery",
        (false, false, None) if m.samples == 0 => "-",
        (false, false, None) => "battery (USB not sensed)",
    }
}

/// What the readings say so far. Lives in [`crate::System::power`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    last: Option<PowerReadout>,
    /// [`crate::System::millis`] of the last reading.
    last_at: Option<u64>,
    /// Awake readings: (awake ms since boot, charge, segment).
    points: VecDeque<(u64, u32, u32)>,
    seg: u32,
    /// The Offs, oldest first (saved in [`FILE`]).
    pub sleeps: Vec<Sleep>,
    /// An Off was added since the launcher last saved.
    pub unsaved: bool,
    /// Readings taken: the Power tab redraws when it changes.
    pub samples: u32,
    pub millivolts: Option<u32>,
    pub charge_milli: Option<u32>,
    /// USB power or charging.
    pub external: bool,
    pub usb: Option<bool>,
    pub charging: bool,
    /// The charger says full (on USB, charge done).
    pub full: bool,
    /// A charger reports its state.
    pub charger: bool,
    /// What the cable is plugged into.
    pub source: UsbSource,
    /// The charge current the charger is set to, mA.
    pub charge_ma: Option<u32>,
    /// The most the charger draws from USB, mA.
    pub input_ma: Option<u32>,
    /// "Charge to 90%" (Settings > Power, saved in [`FILE`]): the platform charges to a lower
    /// voltage, about 90 %.
    pub charge_to_90: bool,
    /// Readings while charging: (boot time, charge), for [`Monitor::time_to_full`].
    charging_points: VecDeque<(u64, u32)>,
    pub cpu_pct: Option<u32>,
    pub top: Vec<Busy>,
    pub cpu_mhz: Option<u32>,
    pub irq_per_s: Option<u32>,
    /// Since boot.
    pub awake_ms: u64,
    pub asleep_ms: u64,
    /// Time with the screen off by the On key (awake), since Pr1sme started.
    pub screen_off_ms: u64,
    busy_since: Option<u64>,
    last_input: u64,
    cpu_high: bool,
}

impl Monitor {
    /// Time for a new reading, at `now_ms` ([`crate::System::millis`]).
    pub fn due(&self, now_ms: u64) -> bool {
        match self.last_at {
            Some(t) => now_ms.saturating_sub(t) >= SAMPLE_EVERY_MS || now_ms < t,
            None => true,
        }
    }

    /// A key or a touch at `now_ms`: the CPU warning wants none for [`CPU_HIGH_MS`].
    pub fn input(&mut self, now_ms: u64) {
        self.last_input = now_ms;
    }

    /// The screen was off (the On key) this long.
    pub fn screen_off(&mut self, ms: u64) {
        self.screen_off_ms += ms;
    }

    /// A new reading, taken at `now_ms`.
    pub fn sample(&mut self, r: PowerReadout, now_ms: u64) {
        self.samples = self.samples.wrapping_add(1);
        self.last_at = Some(now_ms);
        let external = r.charging || r.full || r.usb == Some(true);
        let last = self.last.take().filter(|l| l.boot_ms <= r.boot_ms && l.asleep_ms <= r.asleep_ms);
        let awake = r.boot_ms - r.asleep_ms;
        if let Some(l) = &last {
            let slept = r.asleep_ms - l.asleep_ms;
            if slept >= 1000 {
                self.seg += 1;
                if let (Some(a), Some(b), false) = (l.charge_milli, r.charge_milli, external || self.external) {
                    if slept >= MIN_SLEEP_MS {
                        self.sleeps.push(Sleep { drop_milli: a as i32 - b as i32, asleep_s: (slept / 1000) as u32 });
                        if self.sleeps.len() > SLEEPS_KEPT {
                            self.sleeps.remove(0);
                        }
                        self.unsaved = true;
                    }
                }
            }
            self.cpu_pct = match (l.cpu, r.cpu) {
                (Some((b0, t0)), Some((b1, t1))) if t1 > t0 && b1 >= b0 => Some(((b1 - b0) * 100 / (t1 - t0)) as u32),
                _ => None,
            };
            self.top = match (l.cpu, r.cpu) {
                (Some((_, t0)), Some((_, t1))) if t1 > t0 => top(&l.procs, &r.procs, t1 - t0),
                _ => Vec::new(),
            };
            let awake_s = awake.saturating_sub(l.boot_ms - l.asleep_ms) / 1000;
            self.irq_per_s = match (l.interrupts, r.interrupts) {
                (Some(a), Some(b)) if b >= a && awake_s > 0 => Some(((b - a) / awake_s) as u32),
                _ => None,
            };
        }
        match (r.charge_milli, external) {
            (Some(c), false) => {
                self.points.push_back((awake, c, self.seg));
                while self.points.front().is_some_and(|p| awake - p.0 > WINDOW_MS) {
                    self.points.pop_front();
                }
            }
            // A charge is not drain: what comes after starts a new segment.
            _ => self.seg += 1,
        }
        self.millivolts = r.millivolts;
        self.charge_milli = r.charge_milli;
        self.external = external;
        self.usb = r.usb;
        self.charging = r.charging;
        self.full = r.full && !r.charging;
        self.charger = r.charger;
        self.source = r.source;
        self.charge_ma = r.charge_ma;
        self.input_ma = r.input_ma;
        match (r.charging, r.charge_milli) {
            (true, Some(c)) => {
                self.charging_points.push_back((r.boot_ms, c));
                while self.charging_points.front().is_some_and(|p| r.boot_ms - p.0 > CHARGE_WINDOW_MS) {
                    self.charging_points.pop_front();
                }
            }
            _ => self.charging_points.clear(),
        }
        self.cpu_mhz = r.cpu_mhz;
        self.awake_ms = awake;
        self.asleep_ms = r.asleep_ms;
        self.busy_since = match self.cpu_pct {
            Some(p) if p >= CPU_HIGH_PCT => Some(self.busy_since.unwrap_or(now_ms)),
            _ => None,
        };
        // Once raised, the warning stays while the CPU stays busy (keys pressed to go and look
        // do not hide it); it is raised only with no key for CPU_HIGH_MS.
        self.cpu_high = match self.busy_since {
            Some(since) => {
                self.cpu_high
                    || (now_ms.saturating_sub(since) >= CPU_HIGH_MS
                        && now_ms.saturating_sub(self.last_input) >= CPU_HIGH_MS)
            }
            None => false,
        };
        self.last = Some(r);
    }

    /// The drain while awake.
    pub fn awake(&self) -> Rate {
        if self.external {
            return Rate::External;
        }
        // Per segment: its readings' means, then the shared slope.
        let mut span = 0;
        let (mut sxx, mut sxy) = (0f64, 0f64);
        let mut i = 0;
        let p = &self.points;
        while i < p.len() {
            let j = (i..p.len()).find(|&k| p[k].2 != p[i].2).unwrap_or(p.len());
            let seg = p.range(i..j);
            let n = (j - i) as f64;
            let (t0, c0) = (p[i].0 as f64, p[i].1 as f64);
            let tm = seg.clone().map(|q| q.0 as f64 - t0).sum::<f64>() / n;
            let cm = seg.clone().map(|q| q.1 as f64 - c0).sum::<f64>() / n;
            for q in seg {
                let (dt, dc) = (q.0 as f64 - t0 - tm, q.1 as f64 - c0 - cm);
                sxx += dt * dt;
                sxy += dt * dc;
            }
            span += p[j - 1].0 - p[i].0;
            i = j;
        }
        if span < MIN_SPAN_MS || p.len() < MIN_POINTS || sxx <= 0.0 {
            return Rate::Gathering { have_ms: span, need_ms: MIN_SPAN_MS };
        }
        let per_h = -sxy / sxx * HOUR as f64;
        Rate::Drain { milli_per_h: (per_h.max(0.0) + 0.5) as i64 }
    }

    /// The drain while Off, from the saved Offs (per hour, like [`Monitor::awake`]).
    pub fn off(&self) -> Rate {
        let have: u64 = self.sleeps.iter().map(|s| s.asleep_s as u64 * 1000).sum();
        if have < MIN_OFF_MS {
            return Rate::Gathering { have_ms: have, need_ms: MIN_OFF_MS };
        }
        let drop: i64 = self.sleeps.iter().map(|s| s.drop_milli as i64).sum();
        Rate::Drain { milli_per_h: (drop * HOUR as i64 / have as i64).max(0) }
    }

    /// While charging: the time to full at the rise of the charge over the last
    /// [`CHARGE_WINDOW_MS`] (a least-squares line; the voltage reads high while charging and
    /// stays flat in the charger's last, constant-voltage stage, so this is rough and errs
    /// short).
    pub fn time_to_full(&self) -> Option<Full> {
        if !self.charging {
            return None;
        }
        let p = &self.charging_points;
        let span = match (p.front(), p.back()) {
            (Some(a), Some(b)) => b.0 - a.0,
            _ => 0,
        };
        if span < CHARGE_MIN_SPAN_MS || p.len() < 3 {
            return Some(Full::Measuring { have_ms: span, need_ms: CHARGE_MIN_SPAN_MS });
        }
        let n = p.len() as f64;
        let (t0, c0) = (p[0].0 as f64, p[0].1 as f64);
        let tm = p.iter().map(|q| q.0 as f64 - t0).sum::<f64>() / n;
        let cm = p.iter().map(|q| q.1 as f64 - c0).sum::<f64>() / n;
        let (mut sxx, mut sxy) = (0f64, 0f64);
        for q in p {
            let (dt, dc) = (q.0 as f64 - t0 - tm, q.1 as f64 - c0 - cm);
            sxx += dt * dt;
            sxy += dt * dc;
        }
        let per_ms = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        let target = if self.charge_to_90 { 90_000u32 } else { 100_000 };
        let left = target.saturating_sub(p[p.len() - 1].1) as f64;
        if per_ms <= 0.0 {
            return Some(Full::Flat);
        }
        Some(Full::Minutes((left / per_ms / MIN as f64 + 0.5) as u32))
    }

    /// Hours of awake use left at the current drain, if known.
    pub fn hours_left(&self) -> Option<u32> {
        match (self.awake(), self.charge_milli) {
            (Rate::Drain { milli_per_h }, Some(c)) if milli_per_h > 0 => Some((c as i64 / milli_per_h) as u32),
            _ => None,
        }
    }

    /// Why power use is high now, if it is ([`CPU_HIGH_PCT`], [`DRAIN_HIGH_MILLI_PER_H`]).
    pub fn warning(&self) -> Option<Warning> {
        if self.cpu_high {
            let by = self.top.first().map(|b| b.name.clone());
            return Some(Warning::Cpu { pct: self.cpu_pct.unwrap_or(0), by });
        }
        match self.awake() {
            Rate::Drain { milli_per_h } if milli_per_h >= DRAIN_HIGH_MILLI_PER_H => {
                Some(Warning::Drain { milli_per_h })
            }
            _ => None,
        }
    }

    /// The saved Offs and the "Charge to 90%" setting, for [`FILE`].
    pub fn save(&self) -> String {
        let mut s = format!("{HEADER}\n");
        if self.charge_to_90 {
            s += "charge-to 90\n";
        }
        for x in &self.sleeps {
            s += &format!("sleep {} {}\n", x.drop_milli, x.asleep_s);
        }
        s
    }

    /// Offs and the setting saved earlier ([`Monitor::save`]); lines it does not know are
    /// skipped.
    pub fn load(&mut self, text: &str) {
        if text.lines().next() != Some(HEADER) {
            return;
        }
        self.charge_to_90 = text.lines().any(|l| l.trim() == "charge-to 90");
        let mut v: Vec<Sleep> = text
            .lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                (f.next()? == "sleep").then_some(())?;
                Some(Sleep { drop_milli: f.next()?.parse().ok()?, asleep_s: f.next()?.parse().ok()? })
            })
            .collect();
        v.extend(core::mem::take(&mut self.sleeps));
        let extra = v.len().saturating_sub(SLEEPS_KEPT);
        v.drain(..extra);
        self.sleeps = v;
    }
}

/// The busiest processes between two readings: `total` clock ticks passed.
fn top(before: &[prisme_hal::ProcCpu], now: &[prisme_hal::ProcCpu], total: u64) -> Vec<Busy> {
    let mut v: Vec<Busy> = now
        .iter()
        .filter_map(|p| {
            let b = before.iter().find(|q| q.pid == p.pid && q.name == p.name)?;
            let d = p.ticks.checked_sub(b.ticks).filter(|d| *d > 0)?;
            Some(Busy { pid: p.pid, name: p.name.clone(), pct: ((d * 100 + total / 2) / total) as u32 })
        })
        .collect();
    v.sort_by(|a, b| b.pct.cmp(&a.pct).then(a.pid.cmp(&b.pid)));
    v.truncate(TOP);
    v
}

/// "4.1 %/h" from thousandths of a percent an hour.
pub fn per_hour(milli: i64) -> String {
    format!("{} %/h", tenths(milli))
}

/// Thousandths as "4.1", rounded to the tenth.
fn tenths(milli: i64) -> String {
    let t = (milli.max(0) + 50) / 100;
    format!("{}.{}", t / 10, t % 10)
}

/// "2.4 %/day" from thousandths of a percent an hour.
pub fn per_day(milli_per_h: i64) -> String {
    format!("{} %/day", tenths(milli_per_h * 24))
}

/// On USB, for Settings > Power: what the cable is in and the most drawn from it
/// (`wall charger, 1500 mA in`, `computer port, 500 mA in`), then the charge current.
pub fn charger_rows(m: &Monitor) -> Option<(String, Option<String>)> {
    if m.usb != Some(true) {
        return None;
    }
    let kind = match m.source {
        UsbSource::Wall => "wall charger",
        UsbSource::Computer => "computer port",
        UsbSource::Unknown => "USB",
    };
    let charger = match m.input_ma {
        Some(ma) => format!("{kind}, {ma} mA in"),
        None => kind.into(),
    };
    Some((charger, m.charge_ma.map(|ma| format!("{ma} mA"))))
}

/// While charging, for Settings > Power: the time to full ([`Monitor::time_to_full`]).
pub fn full_in(m: &Monitor) -> Option<String> {
    Some(match m.time_to_full()? {
        Full::Minutes(min) => format!("~{} (at the recent rise)", span(min as u64 * MIN)),
        Full::Measuring { have_ms: 0, .. } => "measuring".into(),
        Full::Measuring { have_ms, need_ms } => format!("measuring ({} of {})", span(have_ms), span(need_ms)),
        Full::Flat => "- (not rising: topping off, or the calculator uses it all)".into(),
    })
}

/// "3 h 05", "12 min", "45 s".
pub fn span(ms: u64) -> String {
    let s = ms / 1000;
    match (s / 3600, s / 60 % 60) {
        (0, 0) => format!("{s} s"),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_hal::power::Fake;
    use prisme_hal::ProcCpu;

    /// A deterministic noise source: ±`amp` thousandths of a percent.
    struct Noise(u64);
    impl Noise {
        fn next(&mut self, amp: i64) -> i64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as i64 % (2 * amp + 1)) - amp
        }
    }

    fn reading(awake: u64, asleep: u64, charge: u32) -> PowerReadout {
        PowerReadout { boot_ms: awake + asleep, asleep_ms: asleep, charge_milli: Some(charge), ..Default::default() }
    }

    fn drain(m: &Monitor) -> i64 {
        match m.awake() {
            Rate::Drain { milli_per_h } => milli_per_h,
            r => panic!("no estimate: {r:?}"),
        }
    }

    #[test]
    fn gathers_then_estimates_through_noise() {
        // 6 %/h with ±1.5 % of reading noise (a noisy ADC), a reading every 10 s.
        let mut m = Monitor::default();
        let mut n = Noise(7);
        let mut t = 0;
        while t < 9 * MIN {
            let c = 80_000 - (t * 6_000 / HOUR) as i64 + n.next(1_500);
            m.sample(reading(t, 0, c as u32), t);
            t += SAMPLE_EVERY_MS;
        }
        assert!(matches!(m.awake(), Rate::Gathering { need_ms: MIN_SPAN_MS, .. }), "{:?}", m.awake());
        while t < 40 * MIN {
            let c = 80_000 - (t * 6_000 / HOUR) as i64 + n.next(1_500);
            m.sample(reading(t, 0, c as u32), t);
            t += SAMPLE_EVERY_MS;
        }
        let d = drain(&m);
        assert!((4_500..7_500).contains(&d), "about 6 %/h: {d}");
        assert!(m.hours_left().is_some_and(|h| (9..15).contains(&h)), "{:?}", m.hours_left());
    }

    #[test]
    fn the_window_forgets_old_readings() {
        let mut m = Monitor::default();
        // An hour at 30 %/h (a game), then three at 3 %/h: only the last two hours count.
        let mut c = 90_000f64;
        for i in 0..(4 * HOUR / SAMPLE_EVERY_MS) {
            let t = i * SAMPLE_EVERY_MS;
            m.sample(reading(t, 0, c as u32), t);
            c -= if t < HOUR { 30_000.0 } else { 3_000.0 } * SAMPLE_EVERY_MS as f64 / HOUR as f64;
        }
        let d = drain(&m);
        assert!((2_900..3_100).contains(&d), "{d}");
    }

    #[test]
    fn an_off_is_not_awake_drain_and_is_counted_apart() {
        let mut m = Monitor::default();
        let f = Fake { drain_milli_per_h: 6_000, off_milli_per_h: 250, ..Fake::default() };
        let (mut awake, mut asleep) = (0, 0);
        for _ in 0..4 {
            for _ in 0..(20 * MIN / SAMPLE_EVERY_MS) {
                m.sample(f.read(awake, asleep), awake);
                awake += SAMPLE_EVERY_MS;
            }
            asleep += 2 * HOUR; // Off: the charge drops 0.5 % meanwhile
        }
        m.sample(f.read(awake, asleep), awake);
        let d = drain(&m);
        assert!((5_900..6_100).contains(&d), "the jumps across Offs are not drain: {d}");
        assert_eq!(m.sleeps.len(), 4);
        assert!(m.unsaved);
        // 0.5 % asleep, plus the ten awake seconds before each wake's reading.
        assert!(matches!(m.off(), Rate::Drain { milli_per_h: 250..=262 }), "{:?}", m.off());
        assert_eq!(per_day(250), "6.0 %/day");
    }

    #[test]
    fn short_offs_and_little_sleep_give_no_off_estimate() {
        let mut m = Monitor::default();
        m.sample(reading(0, 0, 50_000), 0);
        m.sample(reading(1000, 5 * MIN, 50_000), 1000);
        assert!(m.sleeps.is_empty(), "five minutes: too short to count");
        m.sample(reading(2000, 5 * MIN + 2 * HOUR, 49_500), 2000);
        assert_eq!(m.sleeps, [Sleep { drop_milli: 500, asleep_s: 7200 }]);
        assert_eq!(m.off(), Rate::Gathering { have_ms: 2 * HOUR, need_ms: MIN_OFF_MS });
    }

    #[test]
    fn where_the_power_comes_from() {
        let mut m = Monitor::default();
        assert_eq!(power_from(&m), "-", "no reading yet");
        let at = |m: &mut Monitor, r: PowerReadout| {
            let t = m.samples as u64 * SAMPLE_EVERY_MS;
            m.sample(r, t);
        };
        let base = reading(1000, 0, 50_000);
        at(&mut m, PowerReadout { usb: Some(false), charger: true, ..base.clone() });
        assert_eq!(power_from(&m), "battery");
        at(&mut m, PowerReadout { usb: Some(true), charger: true, charging: true, ..base.clone() });
        assert_eq!(power_from(&m), "USB, charging");
        assert_eq!(m.awake(), Rate::External, "no drain estimate while charging");
        at(&mut m, PowerReadout { usb: Some(true), charger: true, full: true, ..base.clone() });
        assert_eq!(power_from(&m), "USB, full");
        at(&mut m, PowerReadout { usb: Some(true), charger: true, ..base.clone() });
        assert_eq!(power_from(&m), "USB, not charging", "the charger reports, and does not charge");
        at(&mut m, PowerReadout { usb: Some(true), ..base.clone() });
        assert_eq!(power_from(&m), "USB", "no charger status: only the cable is known");
        at(&mut m, PowerReadout { usb: None, ..base });
        assert_eq!(power_from(&m), "battery (USB not sensed)");
    }

    #[test]
    fn charge_to_90_is_saved_and_aims_lower() {
        let mut m = Monitor::default();
        assert!(!m.save().contains("charge-to"), "off: nothing saved");
        m.charge_to_90 = true;
        let text = m.save();
        assert!(text.contains("charge-to 90\n"), "{text}");
        let mut n = Monitor::default();
        n.load(&text);
        assert!(n.charge_to_90);
        n.load("pr1sme-power 1\nsleep 100 3600\n");
        assert!(!n.charge_to_90, "a file without it: off");
        // The same rise reaches 90 % sooner than 100 %.
        let charging = |t: u64, c: u32| PowerReadout { charging: true, usb: Some(true), ..reading(t, 0, c) };
        let (mut full, mut ninety) = (Monitor::default(), Monitor { charge_to_90: true, ..Monitor::default() });
        for k in 0..=70u64 {
            let c = 50_000 + k as u32 * 100;
            full.sample(charging(k * SAMPLE_EVERY_MS, c), k * SAMPLE_EVERY_MS);
            ninety.sample(charging(k * SAMPLE_EVERY_MS, c), k * SAMPLE_EVERY_MS);
        }
        match (full.time_to_full(), ninety.time_to_full()) {
            (Some(Full::Minutes(a)), Some(Full::Minutes(b))) => assert!(b < a, "{a} {b}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_charger_rows() {
        let mut m = Monitor::default();
        assert_eq!(charger_rows(&m), None, "no reading");
        let usb = |source, input, charge| PowerReadout {
            usb: Some(true),
            charging: true,
            charger: true,
            source,
            input_ma: input,
            charge_ma: charge,
            ..reading(1000, 0, 50_000)
        };
        m.sample(usb(UsbSource::Wall, Some(1500), Some(1000)), 0);
        assert_eq!(charger_rows(&m), Some(("wall charger, 1500 mA in".into(), Some("1000 mA".into()))));
        assert_eq!(full_in(&m).as_deref(), Some("measuring"));
        m.sample(usb(UsbSource::Computer, Some(500), Some(500)), 10_000);
        assert_eq!(charger_rows(&m), Some(("computer port, 500 mA in".into(), Some("500 mA".into()))));
        m.sample(usb(UsbSource::Unknown, None, None), 20_000);
        assert_eq!(charger_rows(&m), Some(("USB".into(), None)));
        m.sample(PowerReadout { usb: Some(false), ..reading(1000, 0, 50_000) }, 30_000);
        assert_eq!((charger_rows(&m), full_in(&m)), (None, None), "on battery");
    }

    #[test]
    fn time_to_full_from_the_rise() {
        let mut m = Monitor::default();
        assert_eq!(m.time_to_full(), None, "not charging");
        let charging = |t: u64, c: u32| PowerReadout { charging: true, usb: Some(true), ..reading(t, 0, c) };
        m.sample(charging(0, 40_000), 0);
        assert!(matches!(m.time_to_full(), Some(Full::Measuring { have_ms: 0, .. })));
        // 0.5 % a minute (30 %/h): after ten minutes 55 % is left, 110 minutes.
        let mut c = 40_000;
        for k in 1..=60u64 {
            c += 500 / 6; // every 10 s
            m.sample(charging(k * SAMPLE_EVERY_MS, c), k * SAMPLE_EVERY_MS);
        }
        match m.time_to_full() {
            Some(Full::Minutes(min)) => assert!((105..=115).contains(&min), "{min}"),
            other => panic!("{other:?}"),
        }
        // Flat: the last stage.
        let mut f = Monitor::default();
        for k in 0..=70u64 {
            f.sample(charging(k * SAMPLE_EVERY_MS, 99_000), k * SAMPLE_EVERY_MS);
        }
        assert_eq!(f.time_to_full(), Some(Full::Flat));
        // Unplugged: forgotten.
        m.sample(reading(70 * SAMPLE_EVERY_MS, 0, c), 70 * SAMPLE_EVERY_MS);
        assert_eq!(m.time_to_full(), None);
        m.sample(charging(71 * SAMPLE_EVERY_MS, c), 71 * SAMPLE_EVERY_MS);
        assert!(matches!(m.time_to_full(), Some(Full::Measuring { have_ms: 0, .. })), "starts again");
    }

    #[test]
    fn charging_gives_no_estimate_and_splits_the_readings() {
        let mut m = Monitor::default();
        let (mut t, mut asleep, mut c) = (0, 0, 60_000u32);
        let step = |m: &mut Monitor, usb: bool, charging: bool, c: u32, t: u64, asleep: u64| {
            m.sample(PowerReadout { usb: Some(usb), charging, ..reading(t, asleep, c) }, t);
        };
        for _ in 0..90 {
            step(&mut m, false, false, c, t, asleep);
            c -= 17; // about 6 %/h
            t += SAMPLE_EVERY_MS;
        }
        let before = drain(&m);
        for _ in 0..60 {
            step(&mut m, true, true, c, t, asleep);
            c += 200; // charging fast
            t += SAMPLE_EVERY_MS;
            assert_eq!(m.awake(), Rate::External);
            assert_eq!(m.warning(), None);
        }
        // Plugged in but full (not charging): still external.
        step(&mut m, true, false, c, t, asleep);
        assert_eq!(m.awake(), Rate::External);
        // An Off that starts on USB power is not counted either.
        asleep += 3 * HOUR;
        t += SAMPLE_EVERY_MS;
        c -= 900;
        step(&mut m, false, false, c, t, asleep);
        assert!(m.sleeps.is_empty());
        for _ in 0..30 {
            t += SAMPLE_EVERY_MS;
            c -= 17;
            step(&mut m, false, false, c, t, asleep);
        }
        let after = drain(&m);
        assert!((after - before).abs() < 300, "the charge is not negative drain: {before} then {after}");
    }

    #[test]
    fn cpu_and_the_busiest_processes() {
        let mut m = Monitor::default();
        let p = |pid, name: &str, ticks| ProcCpu { pid, name: name.into(), ticks };
        let a = PowerReadout {
            cpu: Some((100, 1000)),
            procs: alloc::vec![p(1, "init", 5), p(210, "pr1sme", 50), p(412, "spin.py", 30), p(500, "giac", 0)],
            interrupts: Some(1000),
            ..reading(10_000, 0, 50_000)
        };
        m.sample(a, 0);
        assert_eq!(m.cpu_pct, None, "one reading: no difference yet");
        let b = PowerReadout {
            cpu: Some((1000, 2000)),
            procs: alloc::vec![p(1, "init", 5), p(210, "pr1sme", 100), p(412, "spin.py", 830), p(501, "sh", 9)],
            interrupts: Some(3000),
            ..reading(20_000, 0, 50_000)
        };
        m.sample(b, 10_000);
        assert_eq!(m.cpu_pct, Some(90));
        assert_eq!(
            m.top,
            [Busy { pid: 412, name: "spin.py".into(), pct: 80 }, Busy { pid: 210, name: "pr1sme".into(), pct: 5 }]
        );
        assert_eq!(m.irq_per_s, Some(200));
    }

    fn busy(m: &mut Monitor, from: u64, to: u64, load: u32) {
        let f = Fake {
            load_pct: load,
            procs: alloc::vec![(412, "spin.py".into(), 9), (210, "pr1sme".into(), 1)],
            ..Fake::default()
        };
        let mut t = from;
        while t <= to {
            m.sample(f.read(t, 0), t);
            t += SAMPLE_EVERY_MS;
        }
    }

    #[test]
    fn a_busy_cpu_with_no_key_warns_after_two_minutes() {
        let mut m = Monitor::default();
        busy(&mut m, 0, 110_000, 95);
        assert_eq!(m.warning(), None, "under two minutes");
        busy(&mut m, 120_000, 130_000, 95);
        assert_eq!(m.warning(), Some(Warning::Cpu { pct: 95, by: Some("spin.py".into()) }));
        // Keys pressed to go and look do not hide it while the CPU stays busy.
        m.input(131_000);
        busy(&mut m, 140_000, 150_000, 95);
        assert!(matches!(m.warning(), Some(Warning::Cpu { .. })));
        // The load goes: no warning.
        busy(&mut m, 160_000, 170_000, 10);
        assert_eq!(m.warning(), None);
        // Busy again while the user types (a long computation they wait for): no warning...
        m.input(175_000);
        busy(&mut m, 180_000, 290_000, 95);
        assert_eq!(m.warning(), None, "a key under two minutes ago");
        m.input(290_000);
        busy(&mut m, 300_000, 400_000, 95);
        assert_eq!(m.warning(), None, "still typing");
        // ...until no key for two minutes.
        busy(&mut m, 410_000, 420_000, 95);
        assert!(matches!(m.warning(), Some(Warning::Cpu { .. })));
        // Half busy is not high.
        let mut m = Monitor::default();
        busy(&mut m, 0, 600_000, CPU_HIGH_PCT - 1);
        assert_eq!(m.warning(), None);
    }

    #[test]
    fn a_fast_drain_warns() {
        let mut m = Monitor::default();
        let f = Fake { drain_milli_per_h: 25_000, load_pct: 5, ..Fake::default() };
        let mut t = 0;
        while t <= 15 * MIN {
            m.sample(f.read(t, 0), t);
            t += SAMPLE_EVERY_MS;
        }
        assert!(matches!(m.warning(), Some(Warning::Drain { milli_per_h: 24_000..=26_000 })), "{:?}", m.warning());
        let mut m = Monitor::default();
        let f = Fake { drain_milli_per_h: 15_000, ..f };
        let mut t = 0;
        while t <= 15 * MIN {
            m.sample(f.read(t, 0), t);
            t += SAMPLE_EVERY_MS;
        }
        assert_eq!(m.warning(), None, "15 %/h is not high");
    }

    #[test]
    fn offs_are_saved_and_loaded() {
        let m = Monitor {
            sleeps: alloc::vec![Sleep { drop_milli: 500, asleep_s: 7200 }, Sleep { drop_milli: -20, asleep_s: 900 }],
            ..Monitor::default()
        };
        let text = m.save();
        assert_eq!(text, "pr1sme-power 1\nsleep 500 7200\nsleep -20 900\n");
        let mut n = Monitor::default();
        n.load(&text);
        assert_eq!(n.sleeps, m.sleeps);
        let mut junk = Monitor::default();
        junk.load("something else\nsleep 1 2\n");
        assert!(junk.sleeps.is_empty(), "not our file");
        junk.load("pr1sme-power 1\nsleep x 2\nwhat 1 2\nsleep 3 4\n");
        assert_eq!(junk.sleeps, [Sleep { drop_milli: 3, asleep_s: 4 }]);
        let mut full = Monitor::default();
        let many: String = (0..40).map(|i| format!("sleep {i} 3600\n")).collect();
        full.load(&format!("pr1sme-power 1\n{many}"));
        assert_eq!(full.sleeps.len(), SLEEPS_KEPT);
        assert_eq!(full.sleeps[0].drop_milli, 8, "the oldest go");
    }

    #[test]
    fn sampling_cadence() {
        let mut m = Monitor::default();
        assert!(m.due(0));
        m.sample(reading(0, 0, 1), 5_000);
        assert!(!m.due(14_999));
        assert!(m.due(15_000));
        assert!(m.due(1_000), "a clock that went back");
    }

    #[test]
    fn texts() {
        assert_eq!(per_hour(4_130), "4.1 %/h");
        assert_eq!(per_hour(4_960), "5.0 %/h");
        assert_eq!(per_hour(0), "0.0 %/h");
        assert_eq!(per_day(100), "2.4 %/day");
        assert_eq!(span(45_000), "45 s");
        assert_eq!(span(12 * MIN + 5000), "12 min");
        assert_eq!(span(3 * HOUR + 5 * MIN), "3 h 05");
    }
}
