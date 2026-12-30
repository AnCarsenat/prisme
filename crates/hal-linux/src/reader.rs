//! The input reader: a thread that empties the event devices as soon as they have something,
//! whatever the launcher is doing.
//!
//! The kernel keeps only a small queue per open event device (64 records for the G2's keypad,
//! where one key press or release takes three: the scan code, the key, the report). While the
//! launcher is busy — Giac working out a long result, a slow frame — keys typed ahead pile up
//! there, and past about ten presses the kernel throws the whole queue away (`SYN_DROPPED`):
//! those keys were lost. This thread reads them into an unbounded queue instead, in order, and
//! the launcher takes them when it is ready ([`Reader::take`]). It also finds the devices again
//! when there are none (a USB keyboard plugged in late).

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use prisme_hal::Event;

use crate::evdev::InputDevice;
use crate::sys;

/// With no input device, look again this often.
pub const RESCAN: Duration = Duration::from_secs(2);

/// What the thread read and the launcher has not taken yet.
#[derive(Debug, Default)]
struct Inbox {
    events: VecDeque<Event>,
    /// The kernel's timestamp of the oldest record that gave one of `events` (if known), and
    /// when that batch was read: for PRISME_TRACE.
    stamp: Option<(Option<u64>, u64)>,
}

/// What [`Reader::take`] got.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub events: usize,
    /// As in [`Inbox::stamp`].
    pub stamp: Option<(Option<u64>, u64)>,
}

/// The launcher's end: wait on [`Reader::fd`], then [`Reader::take`].
pub struct Reader {
    inbox: Arc<Mutex<Inbox>>,
    /// Readable when the thread queued something (or a signal stopped its wait).
    wake: UnixStream,
}

impl Reader {
    /// Start reading `inputs` on a thread of its own; `rescan` finds the devices again when
    /// none is left.
    pub fn spawn(
        inputs: Vec<InputDevice>,
        rescan: impl FnMut() -> Vec<InputDevice> + Send + 'static,
    ) -> io::Result<Reader> {
        let (wake, ring) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        ring.set_nonblocking(true)?;
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let shared = Arc::clone(&inbox);
        std::thread::Builder::new().name("pr1sme-input".into()).spawn(move || {
            sys::block_signals_here();
            run(inputs, rescan, &shared, ring)
        })?;
        Ok(Reader { inbox, wake })
    }

    /// The descriptor to wait on (`poll`) for input.
    pub fn fd(&self) -> RawFd {
        self.wake.as_raw_fd()
    }

    /// Move what was read to `out`, oldest first.
    pub fn take(&self, out: &mut VecDeque<Event>) -> Taken {
        // The wake-ups first: one that comes after this point stays, for the next wait.
        let mut b = [0u8; 64];
        while matches!((&self.wake).read(&mut b), Ok(n) if n > 0) {}
        let mut inbox = self.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = Taken { events: inbox.events.len(), stamp: inbox.stamp.take() };
        out.extend(inbox.events.drain(..));
        taken
    }
}

fn run(
    mut inputs: Vec<InputDevice>,
    mut rescan: impl FnMut() -> Vec<InputDevice>,
    inbox: &Mutex<Inbox>,
    mut ring: UnixStream,
) {
    let mut last_scan = Instant::now();
    let mut out = Vec::new();
    loop {
        if inputs.is_empty() && last_scan.elapsed() >= RESCAN {
            inputs = rescan();
            last_scan = Instant::now();
        }
        let fds: Vec<RawFd> = inputs.iter().map(|i| i.file.as_raw_fd()).collect();
        let wait = inputs.is_empty().then(|| RESCAN.as_millis() as u32);
        let ready = match sys::poll(&fds, wait) {
            Ok(r) => r,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => {
                crate::log!("input: poll: {e}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let mut oldest: Option<u64> = None;
        let mut gone = Vec::new();
        for i in ready {
            match inputs[i].read_events(&mut out) {
                Ok(t) => oldest = crate::min_wait_u64(oldest, t),
                Err(e) => {
                    crate::log!("input {} gone: {e}", inputs[i].path.display());
                    gone.push(i);
                }
            }
        }
        for i in gone.into_iter().rev() {
            inputs.remove(i);
        }
        if out.is_empty() {
            continue;
        }
        {
            let mut inbox = inbox.lock().unwrap_or_else(PoisonError::into_inner);
            if inbox.stamp.is_none() {
                inbox.stamp = Some((oldest, sys::monotonic_us()));
            }
            inbox.events.extend(out.drain(..));
        }
        // Full (the launcher has many wake-ups to read already): it will wake anyway.
        let _ = ring.write(&[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evdev::{Decoder, EVENT_SIZE, EV_KEY, EV_SYN, SYN_REPORT};
    use crate::keymap::{code, Keymap, Kind};
    use prisme_hal::Key;
    use std::fs::File;
    use std::os::fd::OwnedFd;

    fn record(kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut r = vec![0; EVENT_SIZE - 8];
        r.extend(kind.to_ne_bytes());
        r.extend(code.to_ne_bytes());
        r.extend(value.to_ne_bytes());
        r
    }

    /// A stand-in event device: a socket the test writes records into, read by the thread.
    fn fake_keypad() -> (InputDevice, UnixStream) {
        let (dev, feed) = UnixStream::pair().unwrap();
        dev.set_nonblocking(true).unwrap();
        let file = File::from(OwnedFd::from(dev));
        (InputDevice::from_parts("fake".into(), file, Decoder::new(Some(Keymap::new(Kind::Keypad)), None)), feed)
    }

    fn wait_for(r: &Reader, q: &mut VecDeque<Event>, n: usize) {
        let until = Instant::now() + Duration::from_secs(10);
        while q.len() < n && Instant::now() < until {
            let _ = sys::poll(&[r.fd()], Some(100));
            r.take(q);
        }
    }

    /// Swallowed input: keys typed while the launcher was busy (Giac evaluating) filled the
    /// kernel's small queue and were thrown away. The thread empties the device at once, so
    /// the keys wait in order, all of them, however long the launcher takes.
    #[test]
    fn keys_typed_while_the_launcher_is_busy_all_wait() {
        let (dev, mut feed) = fake_keypad();
        let r = Reader::spawn(vec![dev], Vec::new).unwrap();
        // 200 taps: 1200 records, far more than the kernel would keep (64).
        let mut bytes = Vec::new();
        for _ in 0..200 {
            for v in [1, 0] {
                bytes.extend(record(EV_KEY, code::KEY_KP7, v));
                bytes.extend(record(EV_SYN, SYN_REPORT, 0));
            }
        }
        for chunk in bytes.chunks(EVENT_SIZE * 6) {
            feed.write_all(chunk).unwrap();
        }
        // The launcher is busy: it does not read for a while; the thread does.
        std::thread::sleep(Duration::from_millis(200));
        let mut q = VecDeque::new();
        wait_for(&r, &mut q, 400);
        assert_eq!(q.len(), 400);
        assert!(q.iter().enumerate().all(|(i, e)| *e == Event::Key { key: Key::D7, pressed: i % 2 == 0 }));
    }

    #[test]
    fn the_wake_up_comes_with_the_events() {
        let (dev, mut feed) = fake_keypad();
        let r = Reader::spawn(vec![dev], Vec::new).unwrap();
        let mut q = VecDeque::new();
        assert_eq!(r.take(&mut q), Taken::default());
        feed.write_all(&[record(EV_KEY, code::KEY_ENTER, 1), record(EV_SYN, SYN_REPORT, 0)].concat()).unwrap();
        assert_eq!(sys::poll(&[r.fd()], Some(5000)).unwrap(), [0], "readable once something came");
        wait_for(&r, &mut q, 1);
        assert_eq!(q, [Event::Key { key: Key::Enter, pressed: true }]);
        assert_eq!(sys::poll(&[r.fd()], Some(0)).unwrap(), Vec::<usize>::new(), "nothing more to wake for");
    }

    #[test]
    fn a_device_that_goes_is_dropped_and_looked_for_again() {
        let (dev, feed) = fake_keypad();
        let scans = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&scans);
        let r = Reader::spawn(vec![dev], move || {
            *counted.lock().unwrap() += 1;
            Vec::new()
        })
        .unwrap();
        drop(feed); // end of file: the device is gone
        std::thread::sleep(RESCAN + Duration::from_millis(500));
        assert!(*scans.lock().unwrap() >= 1, "looked for again");
        let mut q = VecDeque::new();
        r.take(&mut q);
        assert!(q.is_empty());
    }
}
