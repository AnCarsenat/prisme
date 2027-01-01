//! Linux device backend for Pr1sme (ADR-0010): a [`prisme_hal::Platform`] on the kernel's
//! standard interfaces, so the launcher runs unchanged on the G2 image, in QEMU, or on any
//! Linux board with a framebuffer.
//!
//! | Need | Interface |
//! |---|---|
//! | display | `/dev/fb0`: fbdev ioctls, `mmap`, 16/24/32 bpp ([`fbdev`]) |
//! | keys, touch | evdev `/dev/input/event*`, found by capability ([`evdev`], [`keymap`]) |
//! | waiting | `poll(2)` on the input devices, with the caller's timeout |
//! | backlight | `/sys/class/backlight/*/brightness`, scaled to `max_brightness` |
//! | battery | `/sys/class/power_supply` (gauge, charger status) or an IIO ADC voltage ([`sysfs`]) |
//! | clock | `localtime_r` (`TZ`, else `/etc/localtime`) |
//! | millis | `CLOCK_MONOTONIC` (through `std::time::Instant`), from the backend's creation |
//! | screen off | the On key: backlight off, wait for a key or a touch |
//! | power | battery voltage (8 ADC readings averaged), `/proc` CPU and process times, interrupts, USB power, time asleep: read-only ([`power`]) |
//! | off | Shift+On: suspend to RAM (`/sys/power/state`, opt-in: `PRISME_OFF=mem`), woken by the On key; the RTC's `wakealarm` for the battery checks ([`sleep`]); the screen off if refused |
//! | idle | after N idle minutes, Off (as Shift+On); without a suspend, a command (`pr1sme-poweroff`): a RAM-booted G2 must not drain its cell; held while an inhibit file exists (a NAND kit's long job) |
//! | power-off | Settings > System > Power off, a long Off, a low battery while off: `sync`, then `pr1sme-poweroff` (the kernel's power-off); Off if it returns |
//! | terminal | a login shell on a pseudo-terminal (`openpty`, [`pty`]), for the Shell app, once [`Device::enable_terminal`] |
//!
//! It is its own crate, not a `prisme-hal` feature, so `prisme-hal` stays `no_std` with no
//! `libc`: payloads that never run on Linux (bare metal) never see this code. Everything that
//! can be computed without a device (keymap, evdev decoding, touch scaling, pixel formats,
//! sysfs parsing, configuration) is plain code with unit tests that also run under `qemu-arm`;
//! the system calls are confined to `sys` and `pty` (Linux only), the two modules with `unsafe`.
//!
//! Configuration comes from environment variables, listed on [`Config::from_vars`].

extern crate alloc;

pub mod evdev;
pub mod fbdev;
pub mod keymap;
#[cfg(target_os = "linux")]
pub mod logfwd;
pub mod power;
#[cfg(target_os = "linux")]
pub mod pty;
#[cfg(target_os = "linux")]
pub mod reader;
pub mod sleep;
#[cfg(target_os = "linux")]
mod sys;
pub mod sysfs;

use std::path::PathBuf;
use std::time::{Duration, Instant};

pub use evdev::Calibration;
pub use sysfs::{BatteryConfig, Curve};

/// Log a line to stderr, prefixed for the system log: [`log_line`].
#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::log_line(&format!("pr1sme: {}", format_args!($($t)*))) };
}

/// Write one line to stderr and ignore any error: a closed or full stderr never stops or
/// kills pr1sme (`eprintln!` panics on a failed write, and the release build aborts on a
/// panic). On the calculator stderr is a pipe to the log forwarder (`pr1sme --log-forward`,
/// [`logfwd`]), never the console itself: a write to a console nobody reads blocks.
pub fn log_line(line: &str) {
    write_line(&mut std::io::stderr().lock(), line);
}

/// [`log_line`] to any writer: the line and its newline in one write, errors ignored.
pub fn write_line(w: &mut impl std::io::Write, line: &str) {
    let mut buf = String::with_capacity(line.len() + 1);
    buf.push_str(line);
    buf.push('\n');
    let _ = w.write_all(buf.as_bytes());
}

/// The image's power-off (`/usr/sbin/pr1sme-poweroff`, tools/image board/common): sync, then
/// the kernel's power-off if the board has one (the G2: the SNVS power-off request); exits 3
/// without one, so the caller blanks the screen instead; never returns 0.
pub const POWEROFF_CMD: &str = "pr1sme-poweroff";

/// The default idle inhibit file ([`Config::idle_inhibit`]): in `/run` (a tmpfs), so a reboot
/// clears it. The NAND kits' `/etc/inittab` creates it; `tools/g2/check` refuses a kit without.
pub const IDLE_INHIBIT: &str = "/run/pr1sme-idle-inhibit";

/// What Off (Shift+On, the idle timer; ADR-0003) does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffMode {
    /// Backlight off, wait for a key or a touch, as the On key. Safe everywhere; draws power.
    Blank,
    /// Suspend to RAM (`mem` into `/sys/power/state`; on the i.MX6: DDR in self-refresh, the
    /// ARM core powered down, the PMIC's standby), blanking instead if refused. The G2's
    /// default (board/g2's `/etc/default/pr1sme`).
    Mem,
    /// `standby` (the i.MX6: the ARM core stopped but powered, the oscillator on, no PMIC
    /// standby): lighter, wakes faster, draws more. A fallback if `mem` misbehaves on a board.
    Standby,
    /// `freeze` (suspend-to-idle): the CPU idles, every device suspended; works anywhere.
    Freeze,
}

impl OffMode {
    /// What goes into `/sys/power/state`; `None`: no suspend, the screen off.
    pub fn state(self) -> Option<&'static str> {
        match self {
            OffMode::Blank => None,
            OffMode::Mem => Some("mem"),
            OffMode::Standby => Some("standby"),
            OffMode::Freeze => Some("freeze"),
        }
    }
}

/// Backend settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub fb: PathBuf,
    pub input: PathBuf,
    pub sys: PathBuf,
    /// procfs root (CPU and process times for Settings > Power).
    pub proc: PathBuf,
    /// The console to switch to graphics mode; `None` leaves the console alone.
    pub tty: Option<PathBuf>,
    pub touch: Calibration,
    pub battery: BatteryConfig,
    pub off: OffMode,
    /// When a sleeping Off powers off for real ([`sleep::Guard`]).
    pub guard: sleep::Guard,
    /// The keypad wakes an Off too, not only the On key (`PRISME_WAKE=keys`).
    pub wake_keys: bool,
    /// Idle time before Off (a suspend, as Shift+On) or, without a suspend, before
    /// [`Config::idle_cmd`] runs; `None`: never.
    pub idle_off: Option<Duration>,
    /// The idle power-off when there is no suspend ([`OffMode::Blank`], or the kernel refused).
    pub idle_cmd: String,
    /// While this file exists the idle command never runs: the timer starts over instead. The
    /// NAND kits (install, restore, backup) create it at boot: their long jobs are driven from
    /// the computer and nobody presses a key on the calculator meanwhile. `None`: no inhibit.
    pub idle_inhibit: Option<PathBuf>,
    /// Power off (Settings > System, confirmed; the battery guard of a sleeping Off): run with
    /// `/bin/sh -c` after a `sync`; it does not return when the power goes. If it does, Off (a
    /// suspend) instead ([`Platform::power_off`]).
    pub poweroff_cmd: String,
    /// Log each frame's timings ([`Device`]'s trace): `PRISME_TRACE=1`, or SIGUSR1 at any time.
    pub trace: bool,
    /// Where Pr1sme was started from ([`boot_source`]): `PRISME_BOOT` and `PRISME_BOARD`.
    pub boot: prisme_hal::BootSource,
    /// The files survive a power-off ([`Platform::files_kept`]): `PRISME_FILES=nand`, set by
    /// `pr1sme-session` when `/var/lib/pr1sme` is Pr1sme's UBIFS volume on the NAND.
    pub files_kept: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self::from_vars(|_| None)
    }
}

impl Config {
    /// Settings from the process environment ([`Config::from_vars`]). `PRISME_BOOT` and
    /// `PRISME_BOARD` come from U-Boot's kernel command line: the kernel hands them to init as
    /// variables, and they are also read from `/proc/cmdline` when the environment lacks them
    /// (a shell or a script that did not pass them on).
    pub fn from_env() -> Config {
        let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
        Config::from_vars(|k| {
            std::env::var(k)
                .ok()
                .or_else(|| matches!(k, "PRISME_BOOT" | "PRISME_BOARD").then(|| cmdline_var(&cmdline, k)).flatten())
        })
    }

    /// Settings from variables (`get(name)`), each with a default:
    ///
    /// | Variable | Default | Meaning |
    /// |---|---|---|
    /// | `PRISME_FB` | `/dev/fb0` | framebuffer device |
    /// | `PRISME_INPUT` | `/dev/input` | folder scanned for `event*` |
    /// | `PRISME_SYSFS` | `/sys` | sysfs root (backlight, battery, power) |
    /// | `PRISME_PROC` | `/proc` | procfs root (CPU, processes, interrupts: Settings > Power) |
    /// | `PRISME_TTY` | `/dev/tty0` | console put in graphics mode; `none` to leave it |
    /// | `PRISME_TOUCH` | — | `swap-xy`, `invert-x`, `invert-y` (comma list) |
    /// | `PRISME_BATTERY` | — | `off`: no battery readout |
    /// | `PRISME_BATTERY_ADC` | first `iio:device*/in_voltage1_raw` | IIO raw voltage file |
    /// | `PRISME_BATTERY_RATIO` | `2` | cell voltage / ADC voltage (provisional) |
    /// | `PRISME_BATTERY_CURVE` | [`Curve::DEFAULT`] | `mV:%` points (provisional) |
    /// | `PRISME_OFF` | `blank` | Off (Shift+On): `blank`, `mem` (suspend to RAM), `standby` or `freeze` |
    /// | `PRISME_OFF_MAX` | `72` | hours asleep before a real power-off; `0`: never ([`sleep::Guard`]) |
    /// | `PRISME_OFF_CHECK` | `60` | minutes between the battery checks while asleep (at least 1) |
    /// | `PRISME_LOW_BATTERY` | `5` | percent at which a check powers off; `0`: never |
    /// | `PRISME_WAKE` | `on` | what wakes an Off: `on` (the On key) or `keys` (the keypad too) |
    /// | `PRISME_IDLE_OFF` | `15` | idle minutes before Off (or, with no suspend, `PRISME_IDLE_OFF_CMD`); `0`: never |
    /// | `PRISME_IDLE_OFF_CMD` | `pr1sme-poweroff` | run with `/bin/sh -c` when there is no suspend |
    /// | `PRISME_IDLE_INHIBIT` | [`IDLE_INHIBIT`] | no idle Off or power-off while this file exists; `none`: no inhibit |
    /// | `PRISME_POWEROFF_CMD` | `pr1sme-poweroff` | Power off (Settings, the battery guard), run with `/bin/sh -c` |
    /// | `PRISME_TRACE` | — | `1`: log each frame's timings (also toggled by SIGUSR1) |
    /// | `PRISME_BOOT` | — | `nand`: started from the NAND (U-Boot's `pr1sme_nand`), see [`boot_source`] |
    /// | `PRISME_BOARD` | — | `g2`: the G2's U-Boot (both boots), see [`boot_source`] |
    /// | `PRISME_FILES` | — | `nand`: the apps' files are on the NAND (kept at Off); anything else: in RAM |
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Config {
        let path = |k: &str, d: &str| PathBuf::from(get(k).unwrap_or_else(|| d.into()));
        let tty = match get("PRISME_TTY").as_deref() {
            Some("none") | Some("") => None,
            Some(p) => Some(PathBuf::from(p)),
            None => Some(PathBuf::from("/dev/tty0")),
        };
        let num = |k: &str, d: f32| get(k).and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(d);
        let minutes = num("PRISME_IDLE_OFF", 15.0);
        // Not a positive, finite time (0, negative, NaN, inf): never.
        let positive = |secs: f32| Duration::try_from_secs_f32(secs).ok().filter(|d| !d.is_zero());
        let low = num("PRISME_LOW_BATTERY", 5.0);
        Config {
            fb: path("PRISME_FB", "/dev/fb0"),
            input: path("PRISME_INPUT", "/dev/input"),
            sys: path("PRISME_SYSFS", "/sys"),
            proc: path("PRISME_PROC", "/proc"),
            tty,
            touch: get("PRISME_TOUCH").map(|s| Calibration::parse(&s)).unwrap_or_default(),
            battery: BatteryConfig {
                off: get("PRISME_BATTERY").as_deref() == Some("off"),
                adc: get("PRISME_BATTERY_ADC").map(PathBuf::from),
                ratio: get("PRISME_BATTERY_RATIO").and_then(|s| s.trim().parse().ok()),
                curve: get("PRISME_BATTERY_CURVE").and_then(|s| Curve::parse(&s)),
            },
            off: match get("PRISME_OFF").as_deref().map(str::trim) {
                Some("mem") => OffMode::Mem,
                Some("standby") => OffMode::Standby,
                Some("freeze") => OffMode::Freeze,
                _ => OffMode::Blank,
            },
            guard: sleep::Guard {
                max: positive(num("PRISME_OFF_MAX", 72.0) * 3600.0),
                check: positive(num("PRISME_OFF_CHECK", 60.0) * 60.0)
                    .unwrap_or(Duration::from_secs(3600))
                    .max(sleep::MIN_ALARM),
                low_battery: if low.is_finite() { low.clamp(0.0, 100.0) as u8 } else { 5 },
            },
            wake_keys: get("PRISME_WAKE").is_some_and(|v| v.trim() == "keys"),
            idle_off: positive(minutes * 60.0),
            idle_cmd: get("PRISME_IDLE_OFF_CMD").unwrap_or_else(|| POWEROFF_CMD.into()),
            idle_inhibit: match get("PRISME_IDLE_INHIBIT").as_deref() {
                Some("none") | Some("") => None,
                Some(p) => Some(PathBuf::from(p)),
                None => Some(PathBuf::from(IDLE_INHIBIT)),
            },
            poweroff_cmd: get("PRISME_POWEROFF_CMD").unwrap_or_else(|| POWEROFF_CMD.into()),
            trace: get("PRISME_TRACE").is_some_and(|v| !matches!(v.trim(), "" | "0" | "off")),
            boot: boot_source(get("PRISME_BOOT").as_deref(), get("PRISME_BOARD").as_deref()),
            files_kept: get("PRISME_FILES").as_deref().map(str::trim) == Some("nand"),
        }
    }
}

/// Where Pr1sme was started from, from U-Boot's kernel command line. The G2's U-Boot always
/// passes `PRISME_BOARD=g2`; its NAND boot (`pr1sme_nand`, after the loader's menu) adds
/// `PRISME_BOOT=nand`, the RAM boot adds nothing. Anything else (QEMU): not known.
pub fn boot_source(boot: Option<&str>, board: Option<&str>) -> prisme_hal::BootSource {
    use prisme_hal::BootSource;
    match (boot.map(str::trim), board.map(str::trim)) {
        (Some("nand"), _) => BootSource::Nand,
        (Some("ram"), _) | (None | Some(""), Some("g2")) => BootSource::Ram,
        _ => BootSource::Unknown,
    }
}

/// The value of `name=value` on a kernel command line (`/proc/cmdline`), the last one winning
/// as for the kernel.
pub fn cmdline_var(cmdline: &str, name: &str) -> Option<String> {
    cmdline
        .split_ascii_whitespace()
        .filter_map(|w| w.strip_prefix(name)?.strip_prefix('='))
        .next_back()
        .map(String::from)
}

/// The idle power-off timer: input restarts it; it fires once per idle period.
#[derive(Clone, Debug)]
pub struct Idle {
    limit: Option<Duration>,
    since: Instant,
    fired: bool,
}

impl Idle {
    pub fn new(limit: Option<Duration>, now: Instant) -> Idle {
        Idle { limit, since: now, fired: false }
    }

    /// The user did something.
    pub fn input(&mut self, now: Instant) {
        self.since = now;
        self.fired = false;
    }

    /// Time to power off (and not done yet for this idle period).
    pub fn due(&self, now: Instant) -> bool {
        self.limit.is_some_and(|l| !self.fired && now.duration_since(self.since) >= l)
    }

    pub fn fire(&mut self) {
        self.fired = true;
    }

    /// [`Idle::due`], then [`Idle::fire`]; but when `inhibited()` (asked only when due) the
    /// period starts over instead, as after input: a hold that ends gives a full idle period.
    pub fn check(&mut self, now: Instant, inhibited: impl FnOnce() -> bool) -> IdleCheck {
        if !self.due(now) {
            return IdleCheck::Wait;
        }
        if inhibited() {
            self.since = now;
            return IdleCheck::Held;
        }
        self.fire();
        IdleCheck::Fire
    }

    /// Milliseconds until [`Idle::due`], to bound a wait; `None` when it will not fire.
    pub fn remaining_ms(&self, now: Instant) -> Option<u32> {
        let l = self.limit.filter(|_| !self.fired)?;
        let left = l.saturating_sub(now.duration_since(self.since));
        Some(left.as_millis().min(u32::MAX as u128) as u32)
    }
}

/// What [`Idle::check`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleCheck {
    /// Not idle long enough (or already fired this period, or no limit).
    Wait,
    /// Idle long enough, but the inhibit holds it: the period started over.
    Held,
    /// Run the idle command now.
    Fire,
}

/// The earlier of two optional times.
#[cfg(target_os = "linux")]
fn min_wait_u64(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

/// The shorter of two optional waits (`None`: forever).
pub fn min_wait(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

/// Whether `queued` (what came while the screen was off) wakes it: `Some` on a key press (or a
/// PC keyboard character) or a
/// touch, with `true` when that touch is still down (its Up is still to come, and must not tap).
pub fn wake_up<'a>(queued: impl IntoIterator<Item = &'a prisme_hal::Event>) -> Option<bool> {
    use prisme_hal::{Event, TouchPhase};
    let mut woke = None;
    for e in queued {
        match e {
            Event::Key { pressed: true, .. } | Event::Char(_) => woke = Some(woke.unwrap_or(false)),
            Event::Touch { phase: TouchPhase::Down, .. } => woke = Some(true),
            Event::Touch { phase: TouchPhase::Up, .. } if woke == Some(true) => woke = Some(false),
            _ => {}
        }
    }
    woke
}

/// Frame timings for PRISME_TRACE, in microseconds of `CLOCK_MONOTONIC`: when input came (the
/// kernel's timestamp of the oldest event not yet on screen), when pr1sme read it, when the
/// launcher last got an event (or a timeout) back, and the frame's present.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    /// Kernel time of the oldest event not shown yet, and when it was read.
    input: Option<(u64, u64)>,
    /// Events read since then.
    events: usize,
    /// When `next_event` last returned.
    returned: u64,
    frames: u64,
}

impl Trace {
    /// Events were read at `read`, the oldest stamped `kernel` by the kernel.
    pub fn read(&mut self, kernel: Option<u64>, read: u64, events: usize) {
        if events == 0 {
            return;
        }
        if self.input.is_none() {
            // A timestamp from another clock (a kernel that ignored EVIOCSCLOCKID) or the
            // future reads as "just now".
            let k = kernel.filter(|&k| k <= read).unwrap_or(read);
            self.input = Some((k, read));
        }
        self.events += events;
    }

    /// `next_event` returns at `now`.
    pub fn returned(&mut self, now: u64) {
        self.returned = now;
    }

    /// The launcher waits again (not a poll) with nothing to show: the input it had changed
    /// nothing on screen, it is not pending any more.
    pub fn idle(&mut self) {
        self.input = None;
        self.events = 0;
    }

    /// A frame was presented from `start` to `end` (`rows` rows written): its log line.
    pub fn frame(&mut self, start: u64, end: u64, rows: usize) -> String {
        let ms = |us: u64| us as f64 / 1000.0;
        self.frames += 1;
        let mut s = format!(
            "trace: frame {} draw {:.1} ms, present {:.1} ms ({rows} rows)",
            self.frames,
            ms(start.saturating_sub(self.returned)),
            ms(end.saturating_sub(start))
        );
        if let Some((kernel, read)) = self.input.take() {
            s += &format!(
                "; input to screen {:.1} ms (waiting to be read {:.1} ms, {} events)",
                ms(end.saturating_sub(kernel)),
                ms(read.saturating_sub(kernel)),
                self.events
            );
        }
        self.events = 0;
        s
    }
}

#[cfg(target_os = "linux")]
pub use device::Device;

#[cfg(target_os = "linux")]
pub use sys::{catch_termination, detach_stdin, sync_files, terminated};

#[cfg(target_os = "linux")]
mod device {
    use super::*;
    use crate::evdev::scan;
    use crate::fbdev::Display;
    use crate::reader::{Reader, Taken};
    use crate::sysfs::{Backlight, BatteryReader};
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::io;

    use prisme_hal::{Battery, BootSource, Clock, Event, Framebuffer, Platform, PowerReadout, TouchPhase};

    const BATTERY_EVERY: Duration = Duration::from_secs(10);
    /// ADC readings averaged for each power readout (the ADC is noisy).
    const POWER_ADC_READS: u32 = 8;

    /// The calculator on Linux: framebuffer, evdev, sysfs.
    pub struct Device {
        fb: Framebuffer,
        display: Display,
        _console: Option<sys::GraphicsConsole>,
        /// The thread reading the input devices (`reader`): nothing typed is lost while the
        /// launcher is busy.
        input: Option<Reader>,
        queue: VecDeque<Event>,
        /// After waking from off with a touch: the rest of that touch (to its Up) is not a tap.
        mute_touch: bool,
        backlight: Option<Backlight>,
        /// Level the launcher asked for, restored after an idle blank.
        level: u8,
        idle_blanked: bool,
        battery: Option<BatteryReader>,
        battery_cache: Cell<Option<(Instant, Option<Battery>)>>,
        idle: Idle,
        cfg: Config,
        /// The RTC's `wakealarm` (sysfs), for the battery checks of a sleeping Off.
        rtc: Option<PathBuf>,
        /// After a wake-up from Off: the waking key does nothing ([`sleep::WakeMute`]).
        wake_mute: sleep::WakeMute,
        /// Start of [`Platform::millis`].
        started: Instant,
        /// The Shell app's real shell, once enabled.
        shell: Option<crate::pty::ShellConfig>,
        trace: Trace,
    }

    impl Device {
        /// Open the framebuffer and the input devices. Fails only without a usable
        /// framebuffer; missing input, backlight or battery are logged and done without.
        pub fn open(cfg: Config) -> io::Result<Device> {
            let display =
                Display::open(&cfg.fb).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", cfg.fb.display())))?;
            let l = display.layout();
            log!(
                "display {}: {}x{}, {} bytes per pixel, {} bytes per line",
                cfg.fb.display(),
                l.xres,
                l.yres,
                l.format.bytes,
                l.line_length
            );
            log!("{}", crate::sysfs::cpu_report(&cfg.sys));
            log!("boot source: {:?}", cfg.boot);
            sys::catch_trace_toggle();
            if cfg.trace {
                log!("trace on (PRISME_TRACE): one line per frame; SIGUSR1 switches it off");
            }
            let console = cfg.tty.as_ref().and_then(|t| {
                let r = std::fs::OpenOptions::new().write(true).open(t).and_then(|f| sys::GraphicsConsole::enter(&f));
                if let Err(e) = &r {
                    log!("console {} stays in text mode: {e}", t.display());
                }
                r.ok()
            });
            let backlight = Backlight::find(&cfg.sys);
            match &backlight {
                Some(b) => log!("backlight {} (max {})", b.brightness.display(), b.max),
                None => log!("no backlight control"),
            }
            let battery = BatteryReader::find(&cfg.sys, &cfg.battery);
            match &battery {
                Some(b) => log!("battery: {:?}", b.gauge),
                None => log!("no battery readout"),
            }
            let mut d = Device {
                fb: Framebuffer::new(),
                display,
                _console: console,
                input: None,
                queue: VecDeque::new(),
                mute_touch: false,
                backlight,
                level: 255,
                idle_blanked: false,
                battery,
                battery_cache: Cell::new(None),
                idle: Idle::new(cfg.idle_off, Instant::now()),
                rtc: None,
                wake_mute: sleep::WakeMute::default(),
                cfg,
                started: Instant::now(),
                shell: None,
                trace: Trace::default(),
            };
            d.trace.returned(sys::monotonic_us());
            d.start_input();
            d.set_up_off();
            Ok(d)
        }

        /// Off's wake sources: the On key always (the SNVS power key is a wake-up source in
        /// imx6ul.dtsi), the keypad only with `PRISME_WAKE=keys` (its driver makes it one by
        /// default: switched in sysfs, `power/wakeup`); the RTC alarm for the battery checks.
        fn set_up_off(&mut self) {
            let Some(state) = self.cfg.off.state() else {
                log!("off: the screen off (PRISME_OFF=blank)");
                return;
            };
            let offered = std::fs::read_to_string(self.cfg.sys.join("power/state")).unwrap_or_default();
            if offered.split_whitespace().any(|w| w == state) {
                log!("off: suspend ({state}); offered: {}", offered.trim());
            } else {
                log!("off: the kernel does not offer {state} ({:?}): Off will turn the screen off", offered.trim());
            }
            let wakeup = if self.cfg.wake_keys { "enabled" } else { "disabled" };
            let keypads = self.cfg.sys.join("bus/platform/drivers/imx-keypad");
            for dev in std::fs::read_dir(&keypads).into_iter().flatten().flatten() {
                let f = dev.path().join("power/wakeup");
                if f.exists() {
                    match std::fs::write(&f, wakeup) {
                        Ok(()) => log!("off: keypad wake-up {wakeup} ({})", f.display()),
                        Err(e) => log!("off: keypad wake-up: {}: {e}", f.display()),
                    }
                }
            }
            let alarm = self.cfg.sys.join("class/rtc/rtc0/wakealarm");
            if alarm.exists() {
                let g = self.cfg.guard;
                log!(
                    "off: battery checks every {} min (power-off at {}%), power-off after {} h asleep",
                    g.check.as_secs() / 60,
                    g.low_battery,
                    g.max.map_or("never".into(), |m| format!("{:.1}", m.as_secs_f32() / 3600.0))
                );
                self.rtc = Some(alarm);
            } else {
                log!("off: no RTC wake alarm ({}): no battery checks while off", alarm.display());
            }
        }

        /// Set the RTC wake alarm `d` from now, or clear it (`None`). Always cleared first: the
        /// kernel refuses a new alarm over a pending one, and before any power-off (the SNVS
        /// alarm would turn the calculator back on).
        fn set_alarm(&self, d: Option<Duration>) {
            let Some(f) = &self.rtc else { return };
            if let Err(e) = std::fs::write(f, "0") {
                log!("off: cannot clear the RTC alarm: {e}");
            }
            if let Some(d) = d {
                if let Err(e) = std::fs::write(f, format!("+{}", d.as_secs())) {
                    log!("off: cannot set the RTC alarm: {e}");
                }
            }
        }

        /// The cable in a wall charger or a charging port (the USB PHY's detection).
        fn on_wall_charger(&self) -> bool {
            self.battery.as_ref().is_some_and(|b| b.plugged() && b.source() == prisme_hal::UsbSource::Wall)
        }

        fn now_ms(&self) -> u64 {
            self.started.elapsed().as_millis() as u64
        }

        /// Off: suspend to RAM until the user wakes the calculator, the battery checks in
        /// between ([`sleep`]): each alarm reads the battery and suspends again, or powers off
        /// for real. Files are synced first (the battery may run out while asleep). `false`:
        /// no suspend (not configured, or refused); nothing slept.
        fn sleep(&mut self) -> bool {
            let Some(state) = self.cfg.off.state() else { return false };
            // On a wall charger: no suspend. Asleep, nothing follows the cable (the charger
            // driver drops to a computer's 500 mA); awake with the screen off it charges at
            // full speed, and nothing drains. The idle timer suspends once the cable is out.
            if self.on_wall_charger() {
                log!("off: on a wall charger: no suspend (charging at full speed), the screen off instead");
                return false;
            }
            // A NAND kit's long job (its inittab creates the inhibit file, tools/g2/check
            // requires it) is driven from the computer over USB: never suspend under it.
            if let Some(hold) = self.cfg.idle_inhibit.as_deref().filter(|p| p.exists()) {
                log!("off: no suspend while {} exists (a long job): the screen off instead", hold.display());
                return false;
            }
            let path = self.cfg.sys.join("power/state");
            sync_files();
            self.write_backlight(0);
            let g = self.cfg.guard;
            let mut off = sleep::Off::default();
            loop {
                let alarm = off.alarm(&g, self.rtc.is_some(), self.battery.is_some());
                self.set_alarm(alarm);
                log!(
                    "off: suspending ({state}){}",
                    alarm.map_or(String::new(), |a| format!(", RTC alarm in {} min", a.as_secs() / 60))
                );
                let t0 = sys::boottime_us();
                let r = std::fs::write(&path, state);
                let slept = Duration::from_micros(sys::boottime_us().saturating_sub(t0));
                self.set_alarm(None);
                // EBUSY: a wake-up event during the suspend (On pressed again): awake.
                let busy = match r {
                    Ok(()) => false,
                    Err(e) if e.raw_os_error() == Some(libc::EBUSY) => true,
                    Err(e) => {
                        log!("off: suspend refused ({}: {e})", path.display());
                        if off.slept().is_zero() {
                            return false;
                        }
                        break;
                    }
                };
                // Whatever came before the sleep is old; what comes now is the waking key.
                self.queue.clear();
                self.wake_mute.start(self.now_ms());
                let _ = self.pump(Some(0));
                let mut wake = sleep::classify(slept, alarm, busy || self.wake_mute.pressed());
                if wake == sleep::Wake::Alarm {
                    // The power key's event comes after its debounce: wait a little for it.
                    let _ = self.pump(Some(300));
                    if self.wake_mute.pressed() {
                        wake = sleep::Wake::User;
                    }
                }
                let battery = match wake {
                    sleep::Wake::Alarm => self.battery.as_ref().and_then(|b| b.read()),
                    sleep::Wake::User => None,
                };
                match off.woke(&g, slept, wake, battery) {
                    sleep::Next::Wake => break,
                    sleep::Next::Sleep => log!(
                        "off: battery check after {} min asleep ({}): asleep again",
                        off.slept().as_secs() / 60,
                        battery.map_or("no reading".into(), |b| format!(
                            "{}%{}",
                            b.percent,
                            match (b.charging, b.full, b.plugged) {
                                (true, _, _) => ", charging",
                                (false, true, _) => ", full, on USB",
                                (false, false, true) => ", on USB",
                                _ => "",
                            }
                        ))
                    ),
                    sleep::Next::PowerOff(why) => {
                        match why {
                            sleep::Why::Long(t) => log!("off: asleep {} h: powering off", t.as_secs() / 3600),
                            sleep::Why::LowBattery(p) => log!("off: battery at {p}%: powering off"),
                        }
                        // Returns only if the power was not cut: asleep again (the next check
                        // tries again).
                        self.power_off();
                    }
                }
                self.queue.clear();
            }
            log!("off: awake after {} s asleep", off.slept().as_secs());
            self.queue.clear();
            self.battery_cache.set(None);
            self.idle.input(Instant::now());
            // The display was off: write the next frame whole.
            self.display.invalidate();
            true
        }

        /// Let the Shell app run a real login shell (`$SHELL -l`, else `/bin/sh -l`) on a
        /// pseudo-terminal, starting in `home` ([`Platform::terminal`]). The launcher never
        /// starts it during exam mode.
        pub fn enable_terminal(&mut self, home: &std::path::Path) {
            let cfg = crate::pty::ShellConfig::login(home);
            log!("shell: {} {} in {}", cfg.program.display(), cfg.args.join(" "), home.display());
            self.shell = Some(cfg);
        }

        /// Open the input devices and start the thread that reads them.
        fn start_input(&mut self) {
            let (dir, cal) = (self.cfg.input.clone(), self.cfg.touch);
            let scan_logged = move || {
                let inputs = scan(&dir, cal);
                if inputs.is_empty() {
                    log!("no keyboard or touchscreen in {} (retrying)", dir.display());
                }
                for i in &inputs {
                    log!("input {}", i.describe());
                }
                inputs
            };
            let first = scan_logged.clone();
            match Reader::spawn(first(), scan_logged) {
                Ok(r) => self.input = Some(r),
                Err(e) => log!("input: cannot start the reader: {e}"),
            }
        }

        /// Wait up to `wait` ms for input and queue what came. `Err(Interrupted)` on a signal.
        fn pump(&mut self, wait: Option<u32>) -> io::Result<()> {
            let Some(r) = &self.input else {
                std::thread::sleep(Duration::from_millis(wait.unwrap_or(1000).min(1000) as u64));
                return Ok(());
            };
            let fd = r.fd();
            sys::poll(&[fd], wait)?;
            let mut got = VecDeque::new();
            let Taken { events, stamp } = r.take(&mut got);
            if self.tracing() {
                if let Some((kernel, read)) = stamp {
                    self.trace.read(kernel, read, events);
                }
            }
            if events > 0 {
                self.input_seen();
            }
            let now = self.now_ms();
            for e in got {
                if !self.wake_mute.keep(&e, now) {
                    continue;
                }
                if self.mute_touch {
                    if let Event::Touch { phase, .. } = e {
                        self.mute_touch = phase != TouchPhase::Up;
                        continue;
                    }
                }
                self.queue.push_back(e);
            }
            Ok(())
        }

        fn tracing(&self) -> bool {
            self.cfg.trace != sys::trace_toggled()
        }

        fn input_seen(&mut self) {
            self.idle.input(Instant::now());
            if self.idle_blanked {
                self.idle_blanked = false;
                self.write_backlight(self.level);
            }
        }

        /// The idle timer: Off (a suspend, as Shift+On) when due, or without a suspend the idle
        /// command (a power-off). `true`: it slept, and has woken up (the screen is on).
        fn check_idle(&mut self) -> bool {
            let inhibit = self.cfg.idle_inhibit.as_deref();
            match self.idle.check(Instant::now(), || inhibit.is_some_and(|p| p.exists())) {
                IdleCheck::Wait => return false,
                IdleCheck::Held => {
                    log!("idle: Off held ({} exists)", inhibit.map(|p| p.display().to_string()).unwrap_or_default());
                    return false;
                }
                IdleCheck::Fire => {}
            }
            if self.cfg.off.state().is_some() && self.on_wall_charger() {
                // Charging from a wall charger: the screen off, awake (see `sleep`); the timer
                // starts again and suspends once the cable is out.
                if !self.idle_blanked {
                    log!("idle: on a wall charger: the screen off, no suspend");
                }
                self.idle.input(Instant::now());
                self.write_backlight(0);
                self.idle_blanked = true;
                return false;
            }
            if self.cfg.off.state().is_some() {
                log!("idle: Off (suspend)");
                if self.sleep() {
                    self.idle_blanked = false;
                    self.write_backlight(self.level);
                    return true;
                }
            }
            log!("idle: running {:?}", self.cfg.idle_cmd);
            self.write_backlight(0);
            self.idle_blanked = true;
            match std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(&self.cfg.idle_cmd)
                .stdin(std::process::Stdio::null())
                .status()
            {
                Ok(s) if s.success() => {}
                Ok(s) => log!("idle command failed: {s}"),
                Err(e) => log!("idle command failed: {e}"),
            }
            false
        }

        fn write_backlight(&self, level: u8) {
            if let Some(b) = &self.backlight {
                if let Err(e) = b.set(level) {
                    log!("backlight: {e}");
                }
            }
        }

        /// [`Platform::next_event`] without the trace.
        fn wait_event(&mut self, timeout_ms: Option<u32>) -> Option<Event> {
            if timeout_ms != Some(0) && self.queue.is_empty() && self.tracing() {
                // A real wait with nothing queued: what came before is handled and drew
                // nothing (a key release), so it is no longer waiting for the screen.
                self.trace.idle();
            }
            let deadline = timeout_ms.map(|t| Instant::now() + Duration::from_millis(t as u64));
            loop {
                if let Some(e) = self.queue.pop_front() {
                    return Some(e);
                }
                if sys::terminated() {
                    return None;
                }
                self.check_idle();
                let now = Instant::now();
                let left = deadline.map(|d| d.saturating_duration_since(now).as_millis() as u32);
                if left == Some(0) {
                    // A poll: still read what is already there (the launcher draining its
                    // input before it draws).
                    if timeout_ms == Some(0) && self.pump(Some(0)).is_ok() {
                        if let Some(e) = self.queue.pop_front() {
                            return Some(e);
                        }
                    }
                    return None;
                }
                match self.pump(min_wait(left, self.idle.remaining_ms(now))) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        log!("poll: {e}");
                        return None;
                    }
                }
            }
        }

        /// Off without suspend: wait for a key press or a touch, then drop what was queued. The
        /// key or touch that wakes the screen does nothing else (by design: in the dark, a key
        /// is pressed to see the screen, not to type); a waking touch is muted up to its lift,
        /// or its Up would tap whatever is under the finger (a soft key, RAD/DEG).
        fn blank_until_input(&mut self) {
            self.queue.clear();
            loop {
                if sys::terminated() {
                    return;
                }
                if self.check_idle() {
                    self.queue.clear();
                    return; // woken from the idle Off
                }
                let wait = self.idle.remaining_ms(Instant::now());
                let _ = self.pump(wait);
                let woke = wake_up(&self.queue);
                self.queue.clear();
                if let Some(mute_touch) = woke {
                    self.mute_touch = mute_touch;
                    return;
                }
            }
        }
    }

    impl Platform for Device {
        fn framebuffer(&mut self) -> &mut Framebuffer {
            &mut self.fb
        }

        fn present(&mut self) {
            let start = sys::monotonic_us();
            let rows = self.display.show(self.fb.pixels());
            if self.tracing() {
                let line = self.trace.frame(start, sys::monotonic_us(), rows);
                log!("{line}");
            }
        }

        fn next_event(&mut self, timeout_ms: Option<u32>) -> Option<Event> {
            let e = self.wait_event(timeout_ms);
            if self.tracing() {
                self.trace.returned(sys::monotonic_us());
            }
            e
        }

        fn set_backlight(&mut self, level: u8) {
            self.level = level;
            self.idle_blanked = false;
            self.write_backlight(level);
        }

        fn set_charge_to_90(&mut self, on: bool) {
            let Some(b) = &self.battery else { return };
            match b.set_charge_to_90(on) {
                Ok(true) => log!("charger: charge to {}", if on { "90 % (4.10 V)" } else { "full (4.20 V)" }),
                Ok(false) => {}
                Err(e) => log!("charger: charge voltage not set: {e}"),
            }
        }

        fn boot_source(&self) -> BootSource {
            self.cfg.boot
        }

        fn files_kept(&self) -> bool {
            self.cfg.files_kept
        }

        fn power_off(&mut self) -> bool {
            // A pending RTC alarm would turn the calculator back on.
            self.set_alarm(None);
            sync_files();
            self.write_backlight(0);
            log!("off: files synced; running {:?}", self.cfg.poweroff_cmd);
            match std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(&self.cfg.poweroff_cmd)
                .stdin(std::process::Stdio::null())
                .status()
            {
                Ok(s) => log!("off: {:?} returned ({s}): the calculator is still on", self.cfg.poweroff_cmd),
                Err(e) => log!("off: cannot run {:?}: {e}", self.cfg.poweroff_cmd),
            }
            // What came in meanwhile (the Enter's release, a key pressed in the dark) is not
            // the key that wakes the screen.
            let _ = self.pump(Some(0));
            self.queue.clear();
            false
        }

        fn suspend(&mut self) {
            if self.sleep() {
                return;
            }
            if self.cfg.off.state().is_some() {
                log!("off: no suspend: the screen off instead (a key wakes it)");
            }
            self.screen_off();
        }

        fn screen_off(&mut self) {
            self.blank_until_input();
            self.idle.input(Instant::now());
            self.display.invalidate();
        }

        fn battery(&self) -> Option<Battery> {
            let reader = self.battery.as_ref()?;
            let now = Instant::now();
            if let Some((at, b)) = self.battery_cache.get() {
                if now.duration_since(at) < BATTERY_EVERY {
                    return b;
                }
            }
            let b = reader.read();
            self.battery_cache.set(Some((now, b)));
            b
        }

        fn power(&self) -> Option<PowerReadout> {
            let (boot, mono) = (sys::boottime_us(), sys::monotonic_us());
            let bat = self.battery.as_ref();
            let millivolts = bat.and_then(|b| b.millivolts_avg(POWER_ADC_READS));
            let proc = &self.cfg.proc;
            Some(PowerReadout {
                boot_ms: boot / 1000,
                asleep_ms: boot.saturating_sub(mono) / 1000,
                millivolts,
                charge_milli: bat.and_then(|b| b.charge_milli(millivolts)),
                charging: bat.is_some_and(|b| b.charging()),
                full: bat.is_some_and(|b| b.full() && !b.charging()),
                charger: bat.is_some_and(|b| !b.status.is_empty()),
                source: bat.map_or(prisme_hal::UsbSource::Unknown, |b| b.source()),
                charge_ma: bat.and_then(|b| b.charge_ma()),
                input_ma: bat.and_then(|b| b.input_ma()),
                usb: crate::power::usb_present(&self.cfg.sys),
                cpu: std::fs::read_to_string(proc.join("stat")).ok().and_then(|t| crate::power::parse_stat(&t)),
                procs: crate::power::processes(proc),
                cpu_mhz: crate::power::cpu_mhz(&self.cfg.sys),
                interrupts: std::fs::read_to_string(proc.join("interrupts"))
                    .ok()
                    .map(|t| crate::power::parse_interrupts(&t)),
            })
        }

        fn clock(&self) -> Option<Clock> {
            sys::local_time()
        }

        fn millis(&self) -> Option<u64> {
            // `Instant` is CLOCK_MONOTONIC on Linux: steady, unaffected by setting the time.
            Some(self.started.elapsed().as_millis() as u64)
        }

        fn is_open(&self) -> bool {
            !sys::terminated()
        }

        fn terminal(&self) -> Option<prisme_hal::PtySpawn> {
            self.shell.clone().map(crate::pty::spawner)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults() {
        let c = Config::default();
        assert_eq!(c.fb, PathBuf::from("/dev/fb0"));
        assert_eq!(c.input, PathBuf::from("/dev/input"));
        assert_eq!(c.tty, Some(PathBuf::from("/dev/tty0")));
        assert_eq!(c.off, OffMode::Blank, "suspend is opt-in: the G2's image sets PRISME_OFF=mem");
        assert_eq!(c.guard, sleep::Guard::default());
        assert_eq!(c.guard.max, Some(Duration::from_secs(72 * 3600)));
        assert_eq!(c.guard.check, Duration::from_secs(3600));
        assert_eq!(c.guard.low_battery, 5);
        assert!(!c.wake_keys, "the On key alone wakes an Off, as on HP OS");
        assert_eq!(c.idle_off, Some(Duration::from_secs(15 * 60)));
        assert_eq!(c.idle_cmd, "pr1sme-poweroff", "the image's power-off: the kernel's, or the screen off");
        assert_eq!(c.poweroff_cmd, "pr1sme-poweroff");
        assert_eq!(c.idle_inhibit, Some(PathBuf::from("/run/pr1sme-idle-inhibit")));
        assert!(!c.battery.off);
        assert_eq!(c.boot, prisme_hal::BootSource::Unknown, "no U-Boot said where it booted from");
    }

    #[test]
    fn the_files_are_kept_only_when_the_session_says_so() {
        let cfg = |v: Option<&str>| Config::from_vars(|k| (k == "PRISME_FILES").then(|| v.map(String::from)).flatten());
        assert!(!cfg(None).files_kept, "in RAM unless told");
        assert!(cfg(Some("nand")).files_kept);
        assert!(!cfg(Some("ram")).files_kept);
        assert!(!cfg(Some("")).files_kept);
    }

    #[test]
    fn boot_source_from_the_kernel_command_line() {
        use prisme_hal::BootSource;
        // U-Boot's bootargs (tools/image/external/board/g2/uboot): the RAM boot, then pr1sme_nand.
        let ram = "console=ttymxc0,115200 console=ttyGS0,115200 PRISME_BOARD=g2";
        let nand = "console=ttymxc0,115200 console=ttyGS0,115200 PRISME_BOARD=g2 PRISME_BOOT=nand";
        let from = |line: &str| {
            let line = line.to_string();
            Config::from_vars(move |k| cmdline_var(&line, k)).boot
        };
        assert_eq!(from(ram), BootSource::Ram);
        assert_eq!(from(nand), BootSource::Nand);
        assert_eq!(from("console=ttyAMA0 root=/dev/vda"), BootSource::Unknown, "QEMU: no PRISME_BOARD");
        assert_eq!(boot_source(Some("nand"), None), BootSource::Nand);
        assert_eq!(boot_source(Some("usb"), Some("g2")), BootSource::Unknown, "a value it does not know");
        assert_eq!(cmdline_var("A=1 PRISME_BOOTX=2 PRISME_BOOT=nand", "PRISME_BOOT").as_deref(), Some("nand"));
        assert_eq!(
            cmdline_var("PRISME_BOOT=ram PRISME_BOOT=nand", "PRISME_BOOT").as_deref(),
            Some("nand"),
            "last wins"
        );
        assert_eq!(cmdline_var("PRISME_BOOT", "PRISME_BOOT"), None);
    }

    #[test]
    fn config_from_variables() {
        let vars = [
            ("PRISME_FB", "/dev/fb1"),
            ("PRISME_TTY", "none"),
            ("PRISME_TOUCH", "invert-y"),
            ("PRISME_BATTERY", "off"),
            ("PRISME_BATTERY_RATIO", "1.5"),
            ("PRISME_BATTERY_CURVE", "3000:0,4000:100"),
            ("PRISME_OFF", "mem"),
            ("PRISME_IDLE_OFF", "0"),
            ("PRISME_IDLE_OFF_CMD", "echo bye"),
            ("PRISME_POWEROFF_CMD", "echo off"),
        ];
        let c = Config::from_vars(|k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string()));
        assert_eq!(c.fb, PathBuf::from("/dev/fb1"));
        assert_eq!(c.tty, None);
        assert!(c.touch.invert_y);
        assert!(c.battery.off);
        assert_eq!(c.battery.ratio, Some(1.5));
        assert_eq!(c.battery.curve.unwrap().percent(3500), 50);
        assert_eq!(c.off, OffMode::Mem);
        assert_eq!(c.idle_off, None);
        assert_eq!(c.idle_cmd, "echo bye");
        assert_eq!(c.poweroff_cmd, "echo off");
        let half = Config::from_vars(|k| (k == "PRISME_IDLE_OFF").then(|| "0.5".into()));
        assert_eq!(half.idle_off, Some(Duration::from_secs(30)));
        assert_eq!(c.idle_inhibit, Some(PathBuf::from(IDLE_INHIBIT)));
        for v in ["none", ""] {
            let c = Config::from_vars(|k| (k == "PRISME_IDLE_INHIBIT").then(|| v.into()));
            assert_eq!(c.idle_inhibit, None, "{v:?}");
        }
        let c = Config::from_vars(|k| (k == "PRISME_IDLE_INHIBIT").then(|| "/tmp/hold".into()));
        assert_eq!(c.idle_inhibit, Some(PathBuf::from("/tmp/hold")));
    }

    #[test]
    fn off_settings_from_variables() {
        let one = |k: &'static str, v: &'static str| Config::from_vars(move |n| (n == k).then(|| v.into()));
        for (v, mode) in [
            ("mem", OffMode::Mem),
            ("standby", OffMode::Standby),
            ("freeze", OffMode::Freeze),
            ("blank", OffMode::Blank),
            ("junk", OffMode::Blank),
        ] {
            assert_eq!(one("PRISME_OFF", v).off, mode, "{v}");
        }
        assert_eq!(OffMode::Mem.state(), Some("mem"));
        assert_eq!(OffMode::Standby.state(), Some("standby"));
        assert_eq!(OffMode::Freeze.state(), Some("freeze"));
        assert_eq!(OffMode::Blank.state(), None);
        assert_eq!(one("PRISME_OFF_MAX", "0").guard.max, None, "never");
        assert_eq!(one("PRISME_OFF_MAX", "inf").guard.max, None);
        assert_eq!(one("PRISME_OFF_MAX", "0.5").guard.max, Some(Duration::from_secs(1800)));
        assert_eq!(one("PRISME_OFF_CHECK", "15").guard.check, Duration::from_secs(900));
        assert_eq!(one("PRISME_OFF_CHECK", "0").guard.check, Duration::from_secs(3600), "0: the default");
        assert_eq!(one("PRISME_OFF_CHECK", "0.1").guard.check, sleep::MIN_ALARM, "at least a minute");
        assert_eq!(one("PRISME_LOW_BATTERY", "0").guard.low_battery, 0);
        assert_eq!(one("PRISME_LOW_BATTERY", "250").guard.low_battery, 100);
        assert_eq!(one("PRISME_LOW_BATTERY", "NaN").guard.low_battery, 5);
        assert!(one("PRISME_WAKE", "keys").wake_keys);
        assert!(!one("PRISME_WAKE", "on").wake_keys);
    }

    /// 0 and anything that is not a positive, finite time: no idle power-off, and no panic
    /// (`Duration::from_secs_f32` panics on infinity); unparsable: the default.
    #[test]
    fn idle_minutes_that_mean_never() {
        let idle = |v: &str| Config::from_vars(|k| (k == "PRISME_IDLE_OFF").then(|| v.into())).idle_off;
        for v in ["0", " 0 ", "0.0", "-5", "NaN", "inf", "-inf", "1e40"] {
            assert_eq!(idle(v), None, "{v:?}");
        }
        assert_eq!(idle("junk"), Some(Duration::from_secs(15 * 60)));
        assert_eq!(idle("1"), Some(Duration::from_secs(60)));
    }

    /// A NAND kit's long job: the inhibit holds the power-off for as long as it exists, and the
    /// file is looked at only when the timer is due; once it goes, a full period, then off.
    #[test]
    fn idle_inhibit_holds_the_power_off() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        let mut idle = Idle::new(Some(s(60)), t0);
        let asked = std::cell::Cell::new(0);
        let held = || {
            asked.set(asked.get() + 1);
            true
        };
        assert_eq!(idle.check(t0 + s(59), held), IdleCheck::Wait);
        assert_eq!(asked.get(), 0, "not due: the file is not looked at");
        for k in 1..=100 {
            // An hour and a half of writing, checked every minute: never off.
            assert_eq!(idle.check(t0 + s(60 * k), held), IdleCheck::Held, "minute {k}");
        }
        assert_eq!(asked.get(), 100);
        assert_eq!(idle.remaining_ms(t0 + s(6000)), Some(60_000), "held: a new period");
        // The job is over (file gone): off after a full idle period, once.
        assert_eq!(idle.check(t0 + s(6059), || false), IdleCheck::Wait);
        assert_eq!(idle.check(t0 + s(6060), || false), IdleCheck::Fire);
        assert_eq!(idle.check(t0 + s(6200), || false), IdleCheck::Wait, "once per period");
        // No limit: never, whatever the inhibit.
        let mut never = Idle::new(None, t0);
        assert_eq!(never.check(t0 + s(1 << 20), || false), IdleCheck::Wait);
    }

    #[test]
    fn idle_timer_fires_once_per_idle_period() {
        let t0 = Instant::now();
        let mut idle = Idle::new(Some(Duration::from_secs(60)), t0);
        assert!(!idle.due(t0 + Duration::from_secs(59)));
        assert_eq!(idle.remaining_ms(t0 + Duration::from_secs(59)), Some(1000));
        assert!(idle.due(t0 + Duration::from_secs(60)));
        idle.fire();
        assert!(!idle.due(t0 + Duration::from_secs(120)), "once");
        assert_eq!(idle.remaining_ms(t0), None);
        idle.input(t0 + Duration::from_secs(200));
        assert!(!idle.due(t0 + Duration::from_secs(230)));
        assert!(idle.due(t0 + Duration::from_secs(260)));
        let never = Idle::new(None, t0);
        assert!(!never.due(t0 + Duration::from_secs(1 << 20)));
        assert_eq!(never.remaining_ms(t0), None);
    }

    #[test]
    fn trace_lines() {
        let mut t = Trace::default();
        t.returned(1_000);
        assert_eq!(t.frame(9_000, 11_500, 240), "trace: frame 1 draw 8.0 ms, present 2.5 ms (240 rows)");
        // A key pressed at 20 ms, read at 21 ms, then the frame it caused.
        t.read(Some(20_000), 21_000, 1);
        t.read(Some(22_000), 23_000, 2); // more before the frame: the oldest counts
        t.returned(23_100);
        assert_eq!(
            t.frame(30_000, 31_000, 12),
            "trace: frame 2 draw 6.9 ms, present 1.0 ms (12 rows); input to screen 11.0 ms \
             (waiting to be read 1.0 ms, 3 events)"
        );
        // Input that drew nothing is forgotten when the launcher waits again.
        t.read(Some(40_000), 40_100, 1);
        t.idle();
        assert!(!t.frame(50_000, 50_500, 0).contains("input"));
        // A timestamp from another clock reads as "just now".
        t.read(Some(u64::MAX), 60_000, 1);
        assert!(t.frame(60_000, 61_000, 1).contains("input to screen 1.0 ms (waiting to be read 0.0 ms"));
        assert!(Config::from_vars(|k| (k == "PRISME_TRACE").then(|| "1".into())).trace);
        assert!(!Config::from_vars(|k| (k == "PRISME_TRACE").then(|| "0".into())).trace);
        assert!(!Config::default().trace);
    }

    /// Leaked input: a tap that woke the blanked screen ended with an Up after the wake, which
    /// pressed the soft key (or toggled RAD/DEG) under the finger.
    #[test]
    fn a_waking_touch_is_muted_to_its_lift() {
        use prisme_hal::{Event, Key, TouchPhase};
        let t = |phase| Event::Touch { x: 300, y: 230, phase };
        assert_eq!(wake_up(&[t(TouchPhase::Down)]), Some(true), "its Up is still to come: muted");
        assert_eq!(wake_up(&[t(TouchPhase::Down), t(TouchPhase::Up)]), Some(false), "already lifted");
        assert_eq!(wake_up(&[Event::Key { key: Key::D1, pressed: true }]), Some(false));
        assert_eq!(wake_up(&[Event::Char('a')]), Some(false), "a PC keyboard's character");
        assert_eq!(wake_up(&[Event::Key { key: Key::On, pressed: false }]), None, "On's own release");
        assert_eq!(wake_up(&[]), None);
    }

    #[test]
    fn waits() {
        assert_eq!(min_wait(Some(5), Some(3)), Some(3));
        assert_eq!(min_wait(None, Some(3)), Some(3));
        assert_eq!(min_wait(Some(5), None), Some(5));
        assert_eq!(min_wait(None, None), None);
    }
}
