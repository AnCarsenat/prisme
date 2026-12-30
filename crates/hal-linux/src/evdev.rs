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

/// Like [`decode`], with each record's timestamp in microseconds (the `timeval` the kernel
/// put in front of it: on [`CLOCK_MONOTONIC`](https://man7.org/linux/man-pages/man2/clock_gettime.2.html)
/// once the device was switched to it, `EVIOCSCLOCKID`).
pub fn decode_timed(buf: &[u8]) -> impl Iterator<Item = (RawEvent, u64)> + '_ {
    const W: usize = core::mem::size_of::<usize>();
    buf.chunks_exact(EVENT_SIZE).zip(decode(buf)).map(|(r, e)| {
        let word = |i: usize| {
            let mut b = [0u8; W];
            b.copy_from_slice(&r[i * W..][..W]);
            usize::from_ne_bytes(b) as u64
        };
        (e, word(0).saturating_mul(1_000_000).saturating_add(word(1)))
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

/// The most multitouch slots followed; contacts in higher slots are ignored.
pub const SLOTS: usize = 10;

/// The smallest change in finger distance sent as a pinch step, in thousandths: 3 %. Below it
/// the fingers are taken as still (the controller's jitter is a pixel or two).
pub const PINCH_DEADZONE_MILLI: u32 = 30;

/// One multitouch slot: a finger, while `id >= 0` (`ABS_MT_TRACKING_ID`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Contact {
    id: i32,
    raw: (i32, i32),
}

impl Contact {
    const NONE: Contact = Contact { id: -1, raw: (0, 0) };
}

/// What the contacts are doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    /// At most one finger: Down / Move / Up of the first contact.
    Single,
    /// Two fingers or more: pinch steps from the first two slots in use (`pair`), whose
    /// distance at the last step sent was `dist` panel pixels, `spread` apart horizontally and
    /// vertically.
    Pinch { pair: (usize, usize), dist: f64, spread: (u16, u16) },
    /// A pinch lost a finger: nothing is sent until every finger is up, so the one left
    /// behind neither pans nor taps.
    Ending,
}

/// A touchscreen (or an absolute pointer such as QEMU's tablet): its records become
/// Down / Move / Up in panel pixels, one per `SYN_REPORT`, for the first contact. A device
/// with multitouch slots ([`Touch::with_slots`]) also gives [`Event::Pinch`] while two fingers
/// are down: the centre between them and the change in their distance since the last step
/// (relative, above 1000 = apart), in steps of at least [`PINCH_DEADZONE_MILLI`], with how far
/// apart they are horizontally and vertically and how much each grew (apps zoom one axis when
/// the fingers spread along it). A contact
/// that becomes part of a pinch ends silently (no Up, so no tap), and so does the finger left
/// when the other lifts.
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
    /// The `ABS_MT_POSITION_X/Y` ranges when the device has slots (pinch); `None`: one
    /// contact only.
    mt: Option<(Range, Range)>,
    contacts: [Contact; SLOTS],
    gesture: Gesture,
}

impl Touch {
    pub fn new(axes: (u16, u16), ranges: (Range, Range), cal: Calibration) -> Self {
        let mt = (axes == (ABS_MT_POSITION_X, ABS_MT_POSITION_Y)).then_some(ranges);
        Self {
            axes,
            ranges,
            cal,
            raw: (0, 0),
            slot: 0,
            touching: false,
            sent: None,
            dropped: false,
            mt,
            contacts: [Contact::NONE; SLOTS],
            gesture: Gesture::Single,
        }
    }

    /// Follow the multitouch slots too (the device has `ABS_MT_POSITION_X/Y` with these
    /// ranges), for pinches. Single-finger events still come from `axes`.
    pub fn with_slots(mut self, ranges: (Range, Range)) -> Self {
        self.mt = Some(ranges);
        self
    }

    /// The panel position of the current raw position.
    pub fn position(&self) -> (u16, u16) {
        self.to_panel(self.raw, self.ranges)
    }

    /// A raw position on axes with `ranges`, in panel pixels (calibrated).
    fn to_panel(&self, raw: (i32, i32), ranges: (Range, Range)) -> (u16, u16) {
        let mut x = (raw.0, ranges.0);
        let mut y = (raw.1, ranges.1);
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
        // Every slot's contact, for pinches.
        if e.kind == EV_ABS && self.mt.is_some() {
            if let Some(c) = usize::try_from(self.slot).ok().and_then(|s| self.contacts.get_mut(s)) {
                match e.code {
                    ABS_MT_TRACKING_ID => c.id = e.value,
                    ABS_MT_POSITION_X => c.raw.0 = e.value,
                    ABS_MT_POSITION_Y => c.raw.1 = e.value,
                    _ => {}
                }
            }
        }
        // MT records count only for the first slot.
        let mt = e.code >= ABS_MT_SLOT;
        match (e.kind, e.code) {
            (EV_SYN, SYN_DROPPED) => {
                // Lost records may include a lift: forget the slots rather than wait for a
                // finger that is gone; a pinch in progress ends.
                self.dropped = true;
                self.contacts = [Contact::NONE; SLOTS];
                if self.gesture != Gesture::Single {
                    self.gesture = Gesture::Ending;
                }
            }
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

    /// After dropped records ([`Decoder::resync`]): whether a finger is on the screen now. A
    /// lift that was lost ends the touch (an Up where it was last seen); a finger put down
    /// meanwhile starts at the next report.
    pub fn resync(&mut self, touching: bool) -> Option<Event> {
        self.touching = touching;
        if touching {
            return None;
        }
        match self.gesture {
            Gesture::Single => self.sent.take().map(|(x, y)| Event::Touch { x, y, phase: TouchPhase::Up }),
            _ => {
                self.end(0);
                None
            }
        }
    }

    /// The first two slots with a finger, and how many there are.
    fn fingers(&self) -> (Option<(usize, usize)>, usize) {
        let mut down = self.contacts.iter().enumerate().filter(|(_, c)| c.id >= 0).map(|(i, _)| i);
        let (a, b) = (down.next(), down.next());
        let n = a.is_some() as usize + b.is_some() as usize + down.count();
        (a.zip(b), n)
    }

    /// Two slots' contacts: the centre between them, their distance and their horizontal and
    /// vertical spread, in panel pixels.
    fn pair_geometry(&self, (a, b): (usize, usize)) -> ((u16, u16), f64, (u16, u16)) {
        let ranges = self.mt.unwrap_or(self.ranges);
        let pa = self.to_panel(self.contacts[a].raw, ranges);
        let pb = self.to_panel(self.contacts[b].raw, ranges);
        let centre = (((pa.0 as u32 + pb.0 as u32) / 2) as u16, ((pa.1 as u32 + pb.1 as u32) / 2) as u16);
        let spread = (pa.0.abs_diff(pb.0), pa.1.abs_diff(pb.1));
        let (dx, dy) = (spread.0 as f64, spread.1 as f64);
        (centre, (dx * dx + dy * dy).sqrt().max(1.0), spread)
    }

    fn report(&mut self) -> Option<Event> {
        let (pair, n) = if self.mt.is_some() { self.fingers() } else { (None, 0) };
        match self.gesture {
            Gesture::Single => match pair {
                Some(pair) => {
                    // A second finger: the first one's touch ends here, silently (no Up).
                    let (_, dist, spread) = self.pair_geometry(pair);
                    self.gesture = Gesture::Pinch { pair, dist, spread };
                    self.sent = None;
                    None
                }
                None => self.single(),
            },
            Gesture::Pinch { pair: was, dist, spread: before } => match pair {
                None => {
                    self.gesture = Gesture::Ending;
                    self.end(n);
                    None
                }
                Some(pair) if pair != was => {
                    // Another finger took part: start again from the new pair.
                    let (_, dist, spread) = self.pair_geometry(pair);
                    self.gesture = Gesture::Pinch { pair, dist, spread };
                    None
                }
                Some(pair) => {
                    let (centre, now, spread) = self.pair_geometry(pair);
                    let milli = (now / dist * 1000.0).round().clamp(1.0, u16::MAX as f64) as u32;
                    if milli.abs_diff(1000) < PINCH_DEADZONE_MILLI {
                        return None;
                    }
                    self.gesture = Gesture::Pinch { pair, dist: now, spread };
                    // Spreads are at most the panel size: the changes fit an i16.
                    let change = (spread.0 as i16 - before.0 as i16, spread.1 as i16 - before.1 as i16);
                    Some(Event::Pinch { x: centre.0, y: centre.1, scale_milli: milli as u16, spread, change })
                }
            },
            Gesture::Ending => {
                self.end(n);
                None
            }
        }
    }

    /// After a pinch: back to single touch once no finger is down (`n` contacts left).
    fn end(&mut self, n: usize) {
        if n == 0 && !self.touching {
            self.gesture = Gesture::Single;
            self.sent = None;
        }
    }

    /// One finger: Down, Move or Up of the followed contact.
    fn single(&mut self) -> Option<Event> {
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

/// Bytes of a key-state bitmap (`EVIOCGKEY`): one bit per code up to `KEY_MAX`.
pub const KEY_BYTES: usize = crate::keymap::code::KEY_MAX as usize / 8 + 1;

/// Records → events for one device that may be a keyboard, a touchscreen, or both.
///
/// It follows which keys are down, so that records the kernel dropped (`SYN_DROPPED`: its
/// queue for us was full) lose nothing for good: after the drop it skips to the next report,
/// as the kernel asks, and then [`Decoder::needs_resync`]; the device reads the keys' real
/// state (`EVIOCGKEY`) and [`Decoder::resync`] sends what changed meanwhile — the release of a
/// key that would otherwise stay down, the press of a key still held.
#[derive(Clone, Debug)]
pub struct Decoder {
    pub keys: Option<crate::keymap::Keymap>,
    pub touch: Option<Touch>,
    /// The codes reported down and not up yet.
    held: [u8; KEY_BYTES],
    /// After `SYN_DROPPED`, up to the next report: key records are skipped.
    dropped: bool,
    resync: bool,
}

fn bit_set(bits: &[u8], code: usize) -> bool {
    bits.get(code / 8).is_some_and(|b| b & (1 << (code % 8)) != 0)
}

impl Decoder {
    pub fn new(keys: Option<crate::keymap::Keymap>, touch: Option<Touch>) -> Decoder {
        Decoder { keys, touch, held: [0; KEY_BYTES], dropped: false, resync: false }
    }

    /// A touchscreen's BTN_TOUCH (or a tablet's button) is not a key.
    fn is_touch_button(&self, code: u16) -> bool {
        self.touch.is_some() && matches!(code, BTN_TOUCH | BTN_LEFT)
    }

    pub fn feed(&mut self, e: RawEvent, out: &mut Vec<Event>) {
        match (e.kind, e.code) {
            (EV_SYN, SYN_DROPPED) => self.dropped = true,
            (EV_SYN, SYN_REPORT) if self.dropped => {
                self.dropped = false;
                self.resync = true;
            }
            _ => {}
        }
        if let Some(t) = &mut self.touch {
            if let Some(ev) = t.record(e) {
                out.push(ev);
            }
        }
        if e.kind != EV_KEY || self.is_touch_button(e.code) || self.dropped {
            return;
        }
        let c = e.code as usize;
        if c < KEY_BYTES * 8 {
            match e.value {
                0 => self.held[c / 8] &= !(1 << (c % 8)),
                _ => self.held[c / 8] |= 1 << (c % 8),
            }
        }
        if let Some(k) = &mut self.keys {
            out.extend(k.key(e.code, e.value));
        }
    }

    /// Records were dropped: the device should read the keys' state and call [`Decoder::resync`].
    pub fn needs_resync(&self) -> bool {
        self.resync
    }

    /// After dropped records: `down` is the device's key state now (`EVIOCGKEY`; `None` if it
    /// could not be read: every key is then taken as up, so none stays stuck). Sends the
    /// releases and presses that were lost, and ends a touch whose lift was lost.
    pub fn resync(&mut self, down: Option<&[u8; KEY_BYTES]>, out: &mut Vec<Event>) {
        use crate::keymap::code::{KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_RIGHTCTRL, KEY_RIGHTSHIFT};
        self.resync = false;
        let none = [0u8; KEY_BYTES];
        let down = down.unwrap_or(&none);
        if let Some(t) = &mut self.touch {
            let touching = bit_set(down, BTN_TOUCH as usize) || bit_set(down, BTN_LEFT as usize);
            out.extend(t.resync(touching));
        }
        // The releases first, then the presses: a key let go comes before one held now.
        for c in
            (0..KEY_BYTES * 8).filter(|&c| !bit_set(down, c)).chain((0..KEY_BYTES * 8).filter(|&c| bit_set(down, c)))
        {
            let (was, now) = (bit_set(&self.held, c), bit_set(down, c));
            let code = c as u16;
            if was == now || self.is_touch_button(code) {
                continue;
            }
            // A PC keyboard's lost press is typed already or never: only its modifiers count.
            let pc = self.keys.as_ref().is_some_and(|k| k.kind() == crate::keymap::Kind::Pc);
            if now && pc && !matches!(code, KEY_LEFTSHIFT | KEY_RIGHTSHIFT | KEY_LEFTCTRL | KEY_RIGHTCTRL) {
                continue;
            }
            self.held[c / 8] ^= 1 << (c % 8);
            if let Some(k) = &mut self.keys {
                out.extend(k.key(code, now as i32));
            }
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
                    let t = Touch::new((ax, ay), (rx, ry), cal);
                    // A touchscreen with slots (the G2's Goodix also emulates ABS_X/ABS_Y):
                    // follow them too, for pinches.
                    let slots = bit(&abs, ABS_MT_SLOT) && bit(&abs, ABS_MT_POSITION_X) && bit(&abs, ABS_MT_POSITION_Y);
                    let mt = || {
                        Some((
                            sys::eviocgabs(&file, ABS_MT_POSITION_X).ok()?,
                            sys::eviocgabs(&file, ABS_MT_POSITION_Y).ok()?,
                        ))
                    };
                    Some(match mt().filter(|_| slots && ax == ABS_X) {
                        Some(r) => t.with_slots(r),
                        None => t,
                    })
                }
                None => None,
            };
            // Timestamps on the steady clock, comparable with `Instant` (PRISME_TRACE).
            let _ = sys::eviocsclockid_monotonic(&file);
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
                decoder: Decoder::new(keymap, touch),
                buf: alloc::vec![0; EVENT_SIZE * 64],
            })
        }

        /// A device already open, read with `decoder` (tests: a socket standing in for it).
        pub fn from_parts(path: PathBuf, file: File, decoder: Decoder) -> InputDevice {
            InputDevice { path, name: String::new(), file, decoder, buf: alloc::vec![0; EVENT_SIZE * 64] }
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

        /// Read what is pending. `Err` when the device is gone. Returns the kernel timestamp
        /// (microseconds, `CLOCK_MONOTONIC`) of the oldest record that gave an event, if any.
        pub fn read_events(&mut self, out: &mut Vec<Event>) -> std::io::Result<Option<u64>> {
            let mut oldest: Option<u64> = None;
            loop {
                match self.file.read(&mut self.buf) {
                    Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                    Ok(n) => {
                        for (e, t) in decode_timed(&self.buf[..n]) {
                            let before = out.len();
                            self.decoder.feed(e, out);
                            if self.decoder.needs_resync() {
                                let mut down = [0u8; KEY_BYTES];
                                let ok = sys::eviocgkey(&self.file, &mut down).is_ok();
                                self.decoder.resync(ok.then_some(&down), out);
                            }
                            if out.len() > before && oldest.is_none() {
                                oldest = Some(t);
                            }
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(oldest),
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

    fn mt_only() -> Touch {
        Touch::new(
            (ABS_MT_POSITION_X, ABS_MT_POSITION_Y),
            (Range { min: 0, max: 319 }, Range { min: 0, max: 239 }),
            Calibration::default(),
        )
    }

    /// The G2's Goodix: slots, and the emulated single pointer (ABS_X/ABS_Y, BTN_TOUCH) the
    /// kernel adds for the oldest contact (input_mt_report_pointer_emulation).
    fn goodix() -> Touch {
        let r = (Range { min: 0, max: 319 }, Range { min: 0, max: 239 });
        touch(Calibration::default()).with_slots(r)
    }

    /// One contact's records in its slot (`id` -1: lifted).
    fn finger(slot: i32, id: i32, x: i32, y: i32) -> Vec<RawEvent> {
        let mut v = vec![raw(EV_ABS, ABS_MT_SLOT, slot), raw(EV_ABS, ABS_MT_TRACKING_ID, id)];
        if id >= 0 {
            v.extend([raw(EV_ABS, ABS_MT_POSITION_X, x), raw(EV_ABS, ABS_MT_POSITION_Y, y)]);
        }
        v
    }

    /// A Goodix frame: both fingers' slots (`None`: up), the emulated pointer, SYN.
    fn frame(a: Option<(i32, i32)>, b: Option<(i32, i32)>) -> Vec<RawEvent> {
        let mut v = Vec::new();
        for (slot, f) in [(0, a), (1, b)] {
            match f {
                Some((x, y)) => v.extend(finger(slot, 10 + slot, x, y)),
                None => v.extend(finger(slot, -1, 0, 0)),
            }
        }
        if let Some((x, y)) = a.or(b) {
            v.extend([raw(EV_ABS, ABS_X, x), raw(EV_ABS, ABS_Y, y)]);
        }
        v.push(raw(EV_KEY, BTN_TOUCH, (a.is_some() || b.is_some()) as i32));
        v.push(SYN);
        v
    }

    fn frames(t: &mut Touch, fs: &[Vec<RawEvent>]) -> Vec<Event> {
        fs.iter().flat_map(|f| run(t, f)).collect()
    }

    fn pinches(ev: &[Event]) -> Vec<(u16, u16, u16)> {
        ev.iter()
            .map(|e| match *e {
                Event::Pinch { x, y, scale_milli, .. } => (x, y, scale_milli),
                other => panic!("not a pinch: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn one_finger_on_a_multitouch_screen_is_plain_touch() {
        let ev = frames(
            &mut goodix(),
            &[
                frame(Some((100, 50)), None),
                frame(Some((110, 50)), None),
                frame(Some((110, 50)), None),
                frame(None, None),
            ],
        );
        assert_eq!(
            ev,
            [
                Event::Touch { x: 100, y: 50, phase: TouchPhase::Down },
                Event::Touch { x: 110, y: 50, phase: TouchPhase::Move },
                Event::Touch { x: 110, y: 50, phase: TouchPhase::Up },
            ]
        );
    }

    #[test]
    fn two_fingers_apart_pinch_out() {
        let mut t = goodix();
        let ev = frames(&mut t, &[frame(Some((150, 120)), None)]);
        assert_eq!(ev, [Event::Touch { x: 150, y: 120, phase: TouchPhase::Down }]);
        // The second finger: no event (the first touch ends silently), then the spread.
        let ev = frames(
            &mut t,
            &[
                frame(Some((150, 120)), Some((170, 120))), // 20 px apart
                frame(Some((140, 120)), Some((180, 120))), // 40
                frame(Some((140, 120)), Some((180, 121))), // jitter: below the dead zone
                frame(Some((130, 120)), Some((190, 120))), // 60
            ],
        );
        assert_eq!(pinches(&ev), [(160, 120, 2000), (160, 120, 1500)]);
        let product: f64 = pinches(&ev).iter().map(|p| p.2 as f64 / 1000.0).product();
        assert!((product - 3.0).abs() < 1e-9, "the steps multiply to the whole spread (60 / 20)");
        // The second finger lifts, the first moves on and lifts: no pan, no tap.
        let ev = frames(&mut t, &[frame(Some((130, 120)), None), frame(Some((100, 100)), None), frame(None, None)]);
        assert_eq!(ev, []);
        // Then single touch as before.
        let ev = frames(&mut t, &[frame(Some((5, 6)), None), frame(None, None)]);
        assert_eq!(
            ev,
            [Event::Touch { x: 5, y: 6, phase: TouchPhase::Down }, Event::Touch { x: 5, y: 6, phase: TouchPhase::Up }]
        );
    }

    #[test]
    fn two_fingers_together_pinch_in() {
        let mut t = goodix();
        let ev = frames(
            &mut t,
            &[
                frame(Some((60, 100)), Some((260, 140))), // both in one frame: no Down at all
                frame(Some((110, 110)), Some((210, 130))),
                frame(None, None), // both lift together
            ],
        );
        let p = pinches(&ev);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].0, p[0].1), (160, 120), "around the centre between the fingers");
        assert!(p[0].2 < 1000 && (p[0].2 as i32 - 500).abs() <= 2, "half the distance: {}", p[0].2);
        let ev = frames(&mut t, &[frame(Some((7, 8)), None)]);
        assert_eq!(ev, [Event::Touch { x: 7, y: 8, phase: TouchPhase::Down }], "single touch again");
    }

    /// Each pinch step's horizontal and vertical spread, and how much each grew.
    fn spreads(ev: &[Event]) -> Vec<((u16, u16), (i16, i16))> {
        ev.iter()
            .map(|e| match *e {
                Event::Pinch { spread, change, .. } => (spread, change),
                other => panic!("not a pinch: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_horizontal_pinch_spreads_in_x_only() {
        let ev = frames(
            &mut goodix(),
            &[
                frame(Some((140, 120)), Some((180, 120))), // 40 px apart, side by side
                frame(Some((120, 121)), Some((200, 120))), // 80 (a pixel of jitter in y)
                frame(Some((130, 120)), Some((190, 120))), // 60: together again
            ],
        );
        assert_eq!(spreads(&ev), [((80, 1), (40, 1)), ((60, 0), (-20, -1))]);
    }

    #[test]
    fn a_vertical_pinch_spreads_in_y_only() {
        let ev = frames(
            &mut goodix(),
            &[
                frame(Some((160, 100)), Some((160, 140))), // 40 px apart, one above the other
                frame(Some((160, 80)), Some((161, 160))),  // 80
            ],
        );
        assert_eq!(spreads(&ev), [((1, 80), (1, 40))]);
        assert_eq!(pinches(&ev)[0].2, 2000, "the distance doubled");
    }

    #[test]
    fn a_diagonal_pinch_spreads_in_both() {
        let ev = frames(
            &mut goodix(),
            &[
                frame(Some((150, 110)), Some((170, 130))), // 20 × 20 apart
                frame(Some((140, 100)), Some((180, 140))), // 40 × 40
                frame(Some((145, 105)), Some((175, 135))), // 30 × 30
            ],
        );
        assert_eq!(spreads(&ev), [((40, 40), (20, 20)), ((30, 30), (-10, -10))]);
        // Fingers in reverse order (second finger left of and above the first): the same.
        let ev = frames(
            &mut goodix(),
            &[frame(Some((170, 130)), Some((150, 110))), frame(Some((180, 140)), Some((140, 100)))],
        );
        assert_eq!(spreads(&ev), [((40, 40), (20, 20))]);
    }

    #[test]
    fn multitouch_only_devices_pinch_too() {
        // No ABS_X/ABS_Y: the first slot is the single touch, as before.
        let mut t = mt_only();
        let mut ev = run(&mut t, &[finger(0, 7, 100, 50), vec![SYN]].concat());
        assert_eq!(ev, [Event::Touch { x: 100, y: 50, phase: TouchPhase::Down }]);
        ev = run(&mut t, &[finger(1, 8, 200, 50), vec![SYN]].concat());
        assert_eq!(ev, [], "a second finger: the first touch ends without an Up");
        ev = run(&mut t, &[finger(1, 8, 300, 50), vec![SYN]].concat());
        assert_eq!(pinches(&ev), [(200, 50, 2000)]);
        ev = run(&mut t, &[finger(0, -1, 0, 0), vec![SYN], finger(1, -1, 0, 0), vec![SYN]].concat());
        assert_eq!(ev, []);
        ev = run(&mut t, &[finger(1, 9, 10, 20), vec![SYN], finger(1, -1, 0, 0), vec![SYN]].concat());
        assert_eq!(ev, [], "a finger in another slot only: not followed (as before)");
    }

    #[test]
    fn a_single_touch_device_never_pinches() {
        // QEMU's tablet: ABS_X/ABS_Y only. Slot records (none expected) change nothing.
        let mut t = touch(Calibration::default());
        let ev = run(
            &mut t,
            &[
                raw(EV_ABS, ABS_X, 10),
                raw(EV_KEY, BTN_TOUCH, 1),
                SYN,
                raw(EV_ABS, ABS_MT_SLOT, 1),
                raw(EV_ABS, ABS_MT_TRACKING_ID, 3),
                SYN,
                raw(EV_KEY, BTN_TOUCH, 0),
                SYN,
            ],
        );
        assert_eq!(
            ev,
            [
                Event::Touch { x: 10, y: 0, phase: TouchPhase::Down },
                Event::Touch { x: 10, y: 0, phase: TouchPhase::Up }
            ]
        );
    }

    #[test]
    fn a_pinch_survives_dropped_records() {
        let mut t = goodix();
        frames(&mut t, &[frame(Some((100, 100)), Some((200, 100)))]);
        // Records lost (the lift among them): the pinch ends; the next touch after the
        // fingers are up is plain again.
        let mut ev = run(&mut t, &[raw(EV_SYN, SYN_DROPPED, 0), raw(EV_ABS, ABS_X, 1), SYN]);
        ev.extend(frames(&mut t, &[frame(None, None), frame(Some((30, 40)), None)]));
        assert_eq!(ev, [Event::Touch { x: 30, y: 40, phase: TouchPhase::Down }]);
    }

    #[test]
    fn a_pinch_from_the_bytes_the_kernel_hands_out() {
        // The evdev byte stream of a two-finger spread then a pinch-in, through the decoder.
        let bytes: Vec<u8> = [
            frame(Some((150, 100)), Some((170, 100))),
            frame(Some((140, 100)), Some((180, 100))),
            frame(Some((150, 100)), Some((170, 100))),
            frame(None, None),
        ]
        .concat()
        .iter()
        .flat_map(|r| record(r.kind, r.code, r.value))
        .collect();
        let mut d = Decoder::new(None, Some(goodix()));
        let mut out = Vec::new();
        for e in decode(&bytes) {
            d.feed(e, &mut out);
        }
        let p = pinches(&out);
        assert_eq!(p.len(), 2);
        assert!(p[0].2 > 1000 && p[1].2 < 1000, "{p:?}");
    }

    #[test]
    fn timestamps_decode() {
        let mut buf = Vec::new();
        for (sec, usec) in [(12usize, 345usize), (0, 999_999)] {
            buf.extend(sec.to_ne_bytes());
            buf.extend(usec.to_ne_bytes());
            buf.extend(EV_KEY.to_ne_bytes());
            buf.extend(30u16.to_ne_bytes());
            buf.extend(1i32.to_ne_bytes());
        }
        let v: Vec<_> = decode_timed(&buf).collect();
        assert_eq!(v, [(raw(EV_KEY, 30, 1), 12_000_345), (raw(EV_KEY, 30, 1), 999_999)]);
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

    fn keypad() -> Decoder {
        Decoder::new(Some(crate::keymap::Keymap::new(crate::keymap::Kind::Keypad)), None)
    }

    fn feed_bytes(d: &mut Decoder, recs: &[RawEvent]) -> Vec<Event> {
        let bytes: Vec<u8> = recs.iter().flat_map(|r| record(r.kind, r.code, r.value)).collect();
        let mut out = Vec::new();
        for e in decode(&bytes) {
            d.feed(e, &mut out);
        }
        out
    }

    fn down(codes: &[u16]) -> [u8; KEY_BYTES] {
        let mut b = [0u8; KEY_BYTES];
        for &c in codes {
            b[c as usize / 8] |= 1 << (c % 8);
        }
        b
    }

    use crate::keymap::code::{KEY_KP7, KEY_LEFTSHIFT};
    use prisme_hal::Key;
    const DROP: RawEvent = RawEvent { kind: EV_SYN, code: SYN_DROPPED, value: 0 };

    /// Swallowed input: the kernel dropped records (its queue was full) and with them a key's
    /// release; the key stayed down for the apps (Python's iskeydown, a held Shift) for good.
    #[test]
    fn a_release_lost_in_dropped_records_is_sent_after_them() {
        let mut d = keypad();
        let ev = feed_bytes(&mut d, &[raw(EV_KEY, KEY_LEFTSHIFT, 1), SYN]);
        assert_eq!(ev, [Event::Key { key: Key::Shift, pressed: true }]);
        // Dropped: Shift went up meanwhile; the tail of a packet up to the next report is skipped.
        let ev = feed_bytes(&mut d, &[DROP, raw(EV_KEY, KEY_KP7, 0), SYN]);
        assert_eq!(ev, []);
        assert!(d.needs_resync());
        let mut out = Vec::new();
        d.resync(Some(&down(&[KEY_KP7])), &mut out);
        assert!(!d.needs_resync());
        assert_eq!(
            out,
            [Event::Key { key: Key::Shift, pressed: false }, Event::Key { key: Key::D7, pressed: true }],
            "Shift is up; 7 is held now: its lost press comes too"
        );
        // Then as usual; the state read is now ours.
        let ev = feed_bytes(&mut d, &[raw(EV_KEY, KEY_KP7, 0), SYN]);
        assert_eq!(ev, [Event::Key { key: Key::D7, pressed: false }]);
        let mut out = Vec::new();
        d.resync(None, &mut out);
        assert_eq!(out, [], "nothing held: nothing to release");
    }

    #[test]
    fn a_state_that_cannot_be_read_releases_every_key() {
        let mut d = keypad();
        feed_bytes(&mut d, &[raw(EV_KEY, KEY_KP7, 1), SYN, DROP, SYN]);
        let mut out = Vec::new();
        d.resync(None, &mut out);
        assert_eq!(out, [Event::Key { key: Key::D7, pressed: false }], "no key stays stuck");
    }

    /// Swallowed tap: the lift was among the dropped records, so the touch never ended, and the
    /// next tap was taken for a move of the old one (no Down: nothing pressed).
    #[test]
    fn a_lift_lost_in_dropped_records_ends_the_touch() {
        let mut d = Decoder::new(None, Some(touch(Calibration::default())));
        let ev = feed_bytes(&mut d, &[raw(EV_ABS, ABS_X, 40), raw(EV_KEY, BTN_TOUCH, 1), SYN]);
        assert_eq!(ev, [Event::Touch { x: 40, y: 0, phase: TouchPhase::Down }]);
        feed_bytes(&mut d, &[DROP, SYN]);
        let mut out = Vec::new();
        d.resync(Some(&down(&[])), &mut out);
        assert_eq!(out, [Event::Touch { x: 40, y: 0, phase: TouchPhase::Up }]);
        let ev = feed_bytes(&mut d, &[raw(EV_ABS, ABS_X, 90), raw(EV_KEY, BTN_TOUCH, 1), SYN]);
        assert_eq!(ev, [Event::Touch { x: 90, y: 0, phase: TouchPhase::Down }], "the next tap is a tap");
    }

    #[test]
    fn many_events_in_one_read_all_count() {
        // One read() hands out many records: a key's press, release, and another's, in order.
        let mut d = keypad();
        let ev = feed_bytes(
            &mut d,
            &[raw(EV_KEY, KEY_KP7, 1), SYN, raw(EV_KEY, KEY_KP7, 2), SYN, raw(EV_KEY, KEY_KP7, 0), SYN],
        );
        assert_eq!(
            ev,
            [
                Event::Key { key: Key::D7, pressed: true },
                Event::Key { key: Key::D7, pressed: true },
                Event::Key { key: Key::D7, pressed: false }
            ]
        );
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
        let mut d = Decoder::new(
            Some(crate::keymap::Keymap::new(crate::keymap::Kind::Keypad)),
            Some(touch(Calibration::default())),
        );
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
