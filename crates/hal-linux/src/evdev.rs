//! evdev (`/dev/input/event*`): event records, the touchscreen state machine, and (on Linux) the
//! devices themselves.

use alloc::vec::Vec;

use prisme_hal::{Event, TouchPhase, HEIGHT, WIDTH};

use crate::keymap::code::{BTN_LEFT, BTN_TOUCH};

pub const EV_SYN: u16 = 0;
pub const EV_KEY: u16 = 1;
pub const EV_ABS: u16 = 3;
pub const SYN_REPORT: u16 = 0;
pub const SYN_DROPPED: u16 = 3;
pub const ABS_X: u16 = 0x00;
pub const ABS_Y: u16 = 0x01;
pub const ABS_MT_SLOT: u16 = 0x2f;
pub const ABS_MT_POSITION_X: u16 = 0x35;
pub const ABS_MT_POSITION_Y: u16 = 0x36;
pub const ABS_MT_TRACKING_ID: u16 = 0x39;

/// Size of the kernel's `struct input_event`: a `timeval` of two `unsigned long` (also on
/// 32-bit ARM with a 64-bit `time_t` libc: the kernel ABI keeps `long`), then type, code, value.
pub const EVENT_SIZE: usize = 2 * core::mem::size_of::<usize>() + 8;

/// One evdev record, without its timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawEvent {
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

/// The records in bytes read from an event device (native endianness). A trailing partial
/// record is ignored (the kernel only hands out whole ones).
pub fn decode(buf: &[u8]) -> impl Iterator<Item = RawEvent> + '_ {
    buf.chunks_exact(EVENT_SIZE).map(|r| {
        let t = EVENT_SIZE - 8;
        RawEvent {
            kind: u16::from_ne_bytes([r[t], r[t + 1]]),
            code: u16::from_ne_bytes([r[t + 2], r[t + 3]]),
            value: i32::from_ne_bytes([r[t + 4], r[t + 5], r[t + 6], r[t + 7]]),
        }
    })
}

/// Touch calibration: how the controller's axes sit on the panel. From `PRISME_TOUCH`, a comma
/// list of `swap-xy`, `invert-x`, `invert-y` (swap first, then the inversions on panel axes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calibration {
    pub swap_xy: bool,
    pub invert_x: bool,
    pub invert_y: bool,
}

impl Calibration {
    pub fn parse(s: &str) -> Calibration {
        let mut c = Calibration::default();
        for w in s.split(',').map(str::trim) {
            match w {
                "swap-xy" => c.swap_xy = true,
                "invert-x" => c.invert_x = true,
                "invert-y" => c.invert_y = true,
                _ => {}
            }
        }
        c
    }
}

/// An axis' reported range (`input_absinfo` minimum and maximum).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub min: i32,
    pub max: i32,
}

/// `v` in `range` scaled to `0..size`, clamped.
pub fn scale(v: i32, range: Range, size: u32) -> u16 {
    let span = (range.max as i64 - range.min as i64).max(1);
    let p = (v as i64 - range.min as i64).clamp(0, span);
    (p * (size as i64 - 1) / span) as u16
}

/// A touchscreen (or an absolute pointer such as QEMU's tablet): its records become
/// Down / Move / Up in panel pixels, one per `SYN_REPORT`. Only the first contact is followed
/// (no pinch yet).
#[derive(Clone, Debug)]
pub struct Touch {
    /// The axis codes giving the position: `ABS_X`/`ABS_Y`, or the MT ones.
    axes: (u16, u16),
    ranges: (Range, Range),
    cal: Calibration,
    raw: (i32, i32),
    slot: i32,
    touching: bool,
    /// Position sent with the last Down/Move, while a contact is down.
    sent: Option<(u16, u16)>,
    /// After `SYN_DROPPED`: ignore records up to the next report.
    dropped: bool,
}

impl Touch {
    pub fn new(axes: (u16, u16), ranges: (Range, Range), cal: Calibration) -> Self {
        Self { axes, ranges, cal, raw: (0, 0), slot: 0, touching: false, sent: None, dropped: false }
    }

    /// The panel position of the current raw position.
    pub fn position(&self) -> (u16, u16) {
        let mut x = (self.raw.0, self.ranges.0);
        let mut y = (self.raw.1, self.ranges.1);
        if self.cal.swap_xy {
            core::mem::swap(&mut x, &mut y);
        }
        let mut px = scale(x.0, x.1, WIDTH);
        let mut py = scale(y.0, y.1, HEIGHT);
        if self.cal.invert_x {
            px = (WIDTH - 1) as u16 - px;
        }
        if self.cal.invert_y {
            py = (HEIGHT - 1) as u16 - py;
        }
        (px, py)
    }

    /// Feed one record; returns an event at the end of a report.
    pub fn record(&mut self, e: RawEvent) -> Option<Event> {
        if self.dropped {
            if e.kind == EV_SYN && e.code == SYN_REPORT {
                self.dropped = false;
            }
            return None;
        }
        // MT records count only for the first slot.
        let mt = e.code >= ABS_MT_SLOT;
        match (e.kind, e.code) {
            (EV_SYN, SYN_DROPPED) => self.dropped = true,
            (EV_SYN, SYN_REPORT) => return self.report(),
            (EV_KEY, BTN_TOUCH | BTN_LEFT) => self.touching = e.value != 0,
            (EV_ABS, ABS_MT_SLOT) => self.slot = e.value,
            (EV_ABS, _) if mt && self.slot != 0 => {}
            (EV_ABS, ABS_MT_TRACKING_ID) => self.touching = e.value >= 0,
            (EV_ABS, c) if c == self.axes.0 => self.raw.0 = e.value,
            (EV_ABS, c) if c == self.axes.1 => self.raw.1 = e.value,
            _ => {}
        }
        None
    }

    fn report(&mut self) -> Option<Event> {
        let (x, y) = self.position();
        let phase = match (self.sent, self.touching) {
            (None, true) => TouchPhase::Down,
            (Some(p), true) if p != (x, y) => TouchPhase::Move,
            (Some((x, y)), false) => {
                self.sent = None;
                return Some(Event::Touch { x, y, phase: TouchPhase::Up });
            }
            _ => return None,
        };
        self.sent = Some((x, y));
        Some(Event::Touch { x, y, phase })
    }
}

/// Records → events for one device that may be a keyboard, a touchscreen, or both.
#[derive(Clone, Debug)]
pub struct Decoder {
    pub keys: Option<crate::keymap::Keymap>,
    pub touch: Option<Touch>,
}

impl Decoder {
    pub fn feed(&mut self, e: RawEvent, out: &mut Vec<Event>) {
        if let Some(t) = &mut self.touch {
            if let Some(ev) = t.record(e) {
                out.push(ev);
            }
            // A touchscreen's BTN_TOUCH is not a key.
            if e.kind == EV_KEY && matches!(e.code, BTN_TOUCH | BTN_LEFT) {
                return;
            }
        }
        if let (Some(k), EV_KEY) = (&mut self.keys, e.kind) {
            out.extend(k.key(e.code, e.value));
        }
    }
}

#[cfg(target_os = "linux")]
pub use dev::*;

#[cfg(target_os = "linux")]
mod dev {
    use super::*;
    use crate::keymap::{code::KEY_MAX, direct, Keymap, Kind};
    use crate::sys;
    use alloc::string::String;
    use std::fs::{File, OpenOptions};
    use std::io::{ErrorKind, Read};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};

    /// An open event device.
    pub struct InputDevice {
        pub path: PathBuf,
        pub name: String,
        pub file: File,
        pub decoder: Decoder,
        buf: Vec<u8>,
    }

    fn bit(bits: &[u8], n: u16) -> bool {
        bits.get(n as usize / 8).is_some_and(|b| b & (1 << (n % 8)) != 0)
    }

    impl InputDevice {
        /// Open `path` if it is a keyboard with G2-mapped keys or a touchscreen; `None` for
        /// anything else (mice, sensors) or when it cannot be opened.
        pub fn open(path: &Path, cal: Calibration) -> Option<InputDevice> {
            let file =
                OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path).ok()?;
            let mut types = [0u8; 4];
            sys::eviocgbit(&file, 0, &mut types).ok()?;
            let mut keys = [0u8; KEY_MAX as usize / 8 + 1];
            if bit(&types, EV_KEY) {
                sys::eviocgbit(&file, EV_KEY, &mut keys).ok()?;
            }
            let mut abs = [0u8; 8];
            if bit(&types, EV_ABS) {
                sys::eviocgbit(&file, EV_ABS, &mut abs).ok()?;
            }
            let axes = if bit(&abs, ABS_X) && bit(&abs, ABS_Y) {
                Some((ABS_X, ABS_Y))
            } else if bit(&abs, ABS_MT_POSITION_X) && bit(&abs, ABS_MT_POSITION_Y) {
                Some((ABS_MT_POSITION_X, ABS_MT_POSITION_Y))
            } else {
                None
            };
            let touch = match axes {
                Some((ax, ay)) => {
                    let rx = sys::eviocgabs(&file, ax).ok()?;
                    let ry = sys::eviocgabs(&file, ay).ok()?;
                    Some(Touch::new((ax, ay), (rx, ry), cal))
                }
                None => None,
            };
            let has = |c: u16| bit(&keys, c);
            let kind = Kind::detect(has);
            let mapped = (0..=KEY_MAX).any(|c| has(c) && direct(c).is_some());
            let keymap = (mapped || kind == Kind::Pc).then(|| Keymap::new(kind));
            if keymap.is_none() && touch.is_none() {
                return None;
            }
            let name = sys::eviocgname(&file).unwrap_or_default();
            Some(InputDevice {
                path: path.into(),
                name,
                file,
                decoder: Decoder { keys: keymap, touch },
                buf: alloc::vec![0; EVENT_SIZE * 64],
            })
        }

        /// What it was taken for, for the log.
        pub fn describe(&self) -> String {
            let mut s = alloc::format!("{} \"{}\":", self.path.display(), self.name);
            if let Some(k) = &self.decoder.keys {
                s += match k.kind() {
                    Kind::Pc => " PC keyboard (US layout)",
                    Kind::Keypad => " keypad (G2 keymap)",
                };
            }
            if self.decoder.touch.is_some() {
                s += " touch";
            }
            s
        }

        /// Read what is pending. `Err` when the device is gone.
        pub fn read_events(&mut self, out: &mut Vec<Event>) -> std::io::Result<()> {
            loop {
                match self.file.read(&mut self.buf) {
                    Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                    Ok(n) => {
                        for e in decode(&self.buf[..n]) {
                            self.decoder.feed(e, out);
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
        }
    }

    /// Open every usable `event*` device in `dir`, in name order.
    pub fn scan(dir: &Path, cal: Calibration) -> Vec<InputDevice> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut paths: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("event")))
            .collect();
        paths.sort();
        paths.iter().filter_map(|p| InputDevice::open(p, cal)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn record(kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut r = vec![0xAA; EVENT_SIZE - 8];
        r.extend(kind.to_ne_bytes());
        r.extend(code.to_ne_bytes());
        r.extend(value.to_ne_bytes());
        r
    }

    fn raw(kind: u16, code: u16, value: i32) -> RawEvent {
        RawEvent { kind, code, value }
    }

    #[test]
    fn records_decode_from_bytes() {
        let mut buf = record(EV_KEY, 30, 1);
        buf.extend(record(EV_ABS, ABS_X, -5));
        buf.extend([1, 2, 3]); // partial record
        let v: Vec<_> = decode(&buf).collect();
        assert_eq!(v, [raw(EV_KEY, 30, 1), raw(EV_ABS, ABS_X, -5)]);
        assert_eq!(EVENT_SIZE, if cfg!(target_pointer_width = "32") { 16 } else { 24 });
    }

    #[test]
    fn scaling_clamps_and_reaches_the_edges() {
        let r = Range { min: 0, max: 4095 };
        assert_eq!(scale(0, r, 320), 0);
        assert_eq!(scale(4095, r, 320), 319);
        assert_eq!(scale(5000, r, 320), 319);
        assert_eq!(scale(-3, r, 320), 0);
        assert_eq!(scale(2048, r, 240), 119);
        let odd = Range { min: 100, max: 100 };
        assert_eq!(scale(100, odd, 320), 0, "an empty range does not divide by zero");
        let neg = Range { min: -100, max: 100 };
        assert_eq!(scale(0, neg, 201), 100);
    }

    fn touch(cal: Calibration) -> Touch {
        Touch::new((ABS_X, ABS_Y), (Range { min: 0, max: 319 }, Range { min: 0, max: 239 }), cal)
    }

    fn run(t: &mut Touch, recs: &[RawEvent]) -> Vec<Event> {
        recs.iter().filter_map(|r| t.record(*r)).collect()
    }

    const SYN: RawEvent = RawEvent { kind: EV_SYN, code: SYN_REPORT, value: 0 };

    #[test]
    fn single_touch_down_move_up() {
        let mut t = touch(Calibration::default());
        let ev = run(
            &mut t,
            &[
                raw(EV_ABS, ABS_X, 10),
                raw(EV_ABS, ABS_Y, 20),
                raw(EV_KEY, BTN_TOUCH, 1),
                SYN,
                raw(EV_ABS, ABS_X, 11),
                SYN,
                SYN, // nothing moved
                raw(EV_KEY, BTN_TOUCH, 0),
                SYN,
                raw(EV_ABS, ABS_X, 50),
                SYN, // hovering: nothing
            ],
        );
        assert_eq!(
            ev,
            [
                Event::Touch { x: 10, y: 20, phase: TouchPhase::Down },
                Event::Touch { x: 11, y: 20, phase: TouchPhase::Move },
                Event::Touch { x: 11, y: 20, phase: TouchPhase::Up },
            ]
        );
    }

    #[test]
    fn multitouch_follows_the_first_slot() {
        let mut t = Touch::new(
            (ABS_MT_POSITION_X, ABS_MT_POSITION_Y),
            (Range { min: 0, max: 319 }, Range { min: 0, max: 239 }),
            Calibration::default(),
        );
        let ev = run(
            &mut t,
            &[
                raw(EV_ABS, ABS_MT_SLOT, 0),
                raw(EV_ABS, ABS_MT_TRACKING_ID, 7),
                raw(EV_ABS, ABS_MT_POSITION_X, 100),
                raw(EV_ABS, ABS_MT_POSITION_Y, 50),
                SYN,
                raw(EV_ABS, ABS_MT_SLOT, 1),
                raw(EV_ABS, ABS_MT_TRACKING_ID, 8),
                raw(EV_ABS, ABS_MT_POSITION_X, 300),
                SYN, // second finger: ignored
                raw(EV_ABS, ABS_MT_SLOT, 0),
                raw(EV_ABS, ABS_MT_TRACKING_ID, -1),
                SYN,
            ],
        );
        assert_eq!(
            ev,
            [
                Event::Touch { x: 100, y: 50, phase: TouchPhase::Down },
                Event::Touch { x: 100, y: 50, phase: TouchPhase::Up },
            ]
        );
    }

    #[test]
    fn dropped_records_are_skipped_to_the_next_report() {
        let mut t = touch(Calibration::default());
        let ev = run(
            &mut t,
            &[
                raw(EV_SYN, SYN_DROPPED, 0),
                raw(EV_KEY, BTN_TOUCH, 1),
                SYN,
                raw(EV_ABS, ABS_X, 5),
                raw(EV_KEY, BTN_TOUCH, 1),
                SYN,
            ],
        );
        assert_eq!(ev, [Event::Touch { x: 5, y: 0, phase: TouchPhase::Down }]);
    }

    #[test]
    fn calibration() {
        assert_eq!(
            Calibration::parse("swap-xy, invert-y,bogus"),
            Calibration { swap_xy: true, invert_x: false, invert_y: true }
        );
        let mut t = Touch::new(
            (ABS_X, ABS_Y),
            (Range { min: 0, max: 239 }, Range { min: 0, max: 319 }),
            Calibration::parse("swap-xy,invert-x"),
        );
        t.raw = (0, 0);
        assert_eq!(t.position(), (319, 0));
        t.raw = (239, 319);
        assert_eq!(t.position(), (0, 239));
    }

    #[test]
    fn a_tablet_with_a_button_is_touch_not_keys() {
        let mut d = Decoder {
            keys: Some(crate::keymap::Keymap::new(crate::keymap::Kind::Keypad)),
            touch: Some(touch(Calibration::default())),
        };
        let mut out = Vec::new();
        for r in [raw(EV_ABS, ABS_X, 3), raw(EV_KEY, BTN_LEFT, 1), SYN, raw(EV_KEY, 1, 1), SYN] {
            d.feed(r, &mut out);
        }
        assert_eq!(
            out,
            [
                Event::Touch { x: 3, y: 0, phase: TouchPhase::Down },
                Event::Key { key: prisme_hal::Key::Esc, pressed: true },
            ]
        );
    }
}
