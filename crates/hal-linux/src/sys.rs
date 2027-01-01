//! The few system calls the backend makes that `std` has no wrapper for: fbdev and evdev
//! ioctls, `mmap`, `poll`, signals, local time, the console mode. **All the crate's `unsafe`
//! is here**, each block with its reason.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};

use prisme_hal::Clock;

use crate::evdev::Range;
use crate::fbdev::VarInfo;

/// `_IOC(dir, type, nr, size)` from `include/uapi/asm-generic/ioctl.h` (ARM and x86 use it).
const fn ioc(dir: u32, ty: u8, nr: u8, size: usize) -> u32 {
    (dir << 30) | ((size as u32) << 16) | ((ty as u32) << 8) | nr as u32
}
const IOC_READ: u32 = 2;

const FBIOGET_VSCREENINFO: u32 = 0x4600;
const FBIOGET_FSCREENINFO: u32 = 0x4602;
const KDSETMODE: u32 = 0x4B3A;
const KD_TEXT: libc::c_int = 0;
const KD_GRAPHICS: libc::c_int = 1;

/// `struct fb_fix_screeninfo`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct FixInfo {
    pub id: [u8; 16],
    pub smem_start: libc::c_ulong,
    pub smem_len: u32,
    pub kind: u32,
    pub type_aux: u32,
    pub visual: u32,
    pub xpanstep: u16,
    pub ypanstep: u16,
    pub ywrapstep: u16,
    pub line_length: u32,
    pub mmio_start: libc::c_ulong,
    pub mmio_len: u32,
    pub accel: u32,
    pub capabilities: u16,
    pub reserved: [u16; 2],
}

/// `struct input_absinfo`.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

fn check(rc: libc::c_int) -> io::Result<libc::c_int> {
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc)
    }
}

/// An ioctl that fills `out` (`size_of::<T>()` bytes, as encoded in `req` or implied by it).
///
/// # Safety
/// `req` must be a request whose kernel side writes at most `size_of::<T>()` bytes to its
/// argument, and any bit pattern written must be a valid `T` (plain-data structs here).
unsafe fn ioctl_read<T>(fd: RawFd, req: u32, out: &mut T) -> io::Result<()> {
    // SAFETY: the caller guarantees the size; `out` is a live, exclusive, writable `T`.
    check(unsafe { libc::ioctl(fd, req as _, out as *mut T) }).map(|_| ())
}

pub fn fb_var(f: &File) -> io::Result<VarInfo> {
    let mut v = VarInfo::default();
    // SAFETY: FBIOGET_VSCREENINFO writes one `fb_var_screeninfo`, which `VarInfo` mirrors
    // (160 bytes, checked by a test); all fields are integers.
    unsafe { ioctl_read(f.as_raw_fd(), FBIOGET_VSCREENINFO, &mut v)? };
    Ok(v)
}

pub fn fb_fix(f: &File) -> io::Result<FixInfo> {
    // SAFETY: an all-zero `FixInfo` (integers and integer arrays) is valid.
    let mut v: FixInfo = unsafe { std::mem::zeroed() };
    // SAFETY: FBIOGET_FSCREENINFO writes one `fb_fix_screeninfo`, which `FixInfo` mirrors
    // with the same C layout on every Linux target; all fields are integers.
    unsafe { ioctl_read(f.as_raw_fd(), FBIOGET_FSCREENINFO, &mut v)? };
    Ok(v)
}

/// `EVIOCGBIT(ev, len)`: the capability bitmap for event type `ev` (0: the types).
pub fn eviocgbit(f: &File, ev: u16, out: &mut [u8]) -> io::Result<()> {
    let req = ioc(IOC_READ, b'E', 0x20 + ev as u8, out.len());
    // SAFETY: the request encodes `out.len()`, so the kernel writes at most that many bytes
    // into `out`, which is live and exclusively borrowed.
    check(unsafe { libc::ioctl(f.as_raw_fd(), req as _, out.as_mut_ptr()) }).map(|_| ())
}

/// `EVIOCGKEY(len)`: which keys are down now, one bit per code.
pub fn eviocgkey(f: &File, out: &mut [u8]) -> io::Result<()> {
    let req = ioc(IOC_READ, b'E', 0x18, out.len());
    // SAFETY: the request encodes `out.len()`, so the kernel writes at most that many bytes
    // into `out`, which is live and exclusively borrowed.
    check(unsafe { libc::ioctl(f.as_raw_fd(), req as _, out.as_mut_ptr()) }).map(|_| ())
}

/// Block every signal in the calling thread (a helper thread): SIGTERM, SIGINT and SIGUSR1
/// then always reach the main thread, whose waits they interrupt (`poll`: EINTR).
pub fn block_signals_here() {
    // SAFETY: `set` is a live sigset_t filled by sigfillset; pthread_sigmask only reads it
    // and changes this thread's mask; the old mask is not asked for (null).
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut set);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

/// `EVIOCGABS(axis)`: an absolute axis' range.
pub fn eviocgabs(f: &File, axis: u16) -> io::Result<Range> {
    let mut a = AbsInfo::default();
    let req = ioc(IOC_READ, b'E', 0x40 + axis as u8, std::mem::size_of::<AbsInfo>());
    // SAFETY: the request encodes size_of::<AbsInfo>() (24 bytes, the kernel struct); all
    // fields are integers.
    unsafe { ioctl_read(f.as_raw_fd(), req, &mut a)? };
    Ok(Range { min: a.minimum, max: a.maximum })
}

/// `EVIOCGNAME`: the device's name.
pub fn eviocgname(f: &File) -> Option<String> {
    let mut buf = [0u8; 128];
    let req = ioc(IOC_READ, b'E', 0x06, buf.len());
    // SAFETY: the request encodes the buffer length; the kernel writes at most that much.
    let n = check(unsafe { libc::ioctl(f.as_raw_fd(), req as _, buf.as_mut_ptr()) }).ok()? as usize;
    let s = &buf[..n.min(buf.len())];
    let s = s.split(|&b| b == 0).next().unwrap_or(s);
    Some(String::from_utf8_lossy(s).into_owned())
}

const IOC_WRITE: u32 = 1;

/// `EVIOCSCLOCKID`: stamp the device's events with `CLOCK_MONOTONIC` (default: the wall
/// clock), so they compare with [`monotonic_us`] (PRISME_TRACE's latencies).
pub fn eviocsclockid_monotonic(f: &File) -> io::Result<()> {
    let id: libc::c_int = libc::CLOCK_MONOTONIC;
    let req = ioc(IOC_WRITE, b'E', 0xa0, std::mem::size_of::<libc::c_int>());
    // SAFETY: EVIOCSCLOCKID reads one `int` from the pointer, which points at a live `c_int`.
    check(unsafe { libc::ioctl(f.as_raw_fd(), req as _, &id as *const libc::c_int) }).map(|_| ())
}

/// `CLOCK_MONOTONIC` in microseconds (the clock of evdev timestamps after
/// [`eviocsclockid_monotonic`], and of `std::time::Instant`).
pub fn monotonic_us() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a live, writable timespec; CLOCK_MONOTONIC always exists on Linux.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000 + ts.tv_nsec as u64 / 1000
}

/// `CLOCK_BOOTTIME` in microseconds: as `CLOCK_MONOTONIC`, but it also counts the time spent
/// suspended (the kernel adds it from the RTC at resume): how long an Off slept.
pub fn boottime_us() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a live, writable timespec; CLOCK_BOOTTIME exists since Linux 2.6.39.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
    ts.tv_sec as u64 * 1_000_000 + ts.tv_nsec as u64 / 1000
}

/// A shared, writable memory mapping of a file (the framebuffer), unmapped on drop.
pub struct Mapping {
    ptr: *mut u8,
    len: usize,
}

impl Mapping {
    pub fn new(f: &File, len: usize) -> io::Result<Mapping> {
        // SAFETY: a fresh mapping (address chosen by the kernel) of `len` bytes of an open fd;
        // it aliases no Rust object. The result is checked against MAP_FAILED.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                f.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapping { ptr: ptr.cast(), len })
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` is a live mapping of `len` writable bytes owned by `self` until drop;
        // `&mut self` makes this the only Rust reference to it. (The kernel scanning it out
        // concurrently only reads.)
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: unmaps exactly the region mapped in `new`; no reference to it outlives `self`.
        unsafe { libc::munmap(self.ptr.cast(), self.len) };
    }
}

/// Wait until one of `fds` is readable, at most `timeout_ms` (`None`: forever). Returns the
/// indices of the readable ones; empty on timeout. `Err(Interrupted)` when a signal came.
pub fn poll(fds: &[RawFd], timeout_ms: Option<u32>) -> io::Result<Vec<usize>> {
    let mut pfds: Vec<libc::pollfd> =
        fds.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    let timeout = timeout_ms.map_or(-1, |t| t.min(i32::MAX as u32) as libc::c_int);
    // SAFETY: `pfds` is a live array of `pfds.len()` pollfd structs the kernel may update.
    check(unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, timeout) })?;
    Ok(pfds.iter().enumerate().filter(|(_, p)| p.revents != 0).map(|(i, _)| i).collect())
}

static TERMINATED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    // Async-signal-safe: one atomic store.
    TERMINATED.store(true, Ordering::SeqCst);
}

/// Make SIGTERM and SIGINT ask for a clean exit ([`terminated`]) instead of killing the
/// process. `poll` then returns early (EINTR), so the main loop notices at once.
pub fn catch_termination() {
    for sig in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: an all-zero sigaction is a valid "no flags, empty mask" value; the handler
        // only does an atomic store, which is async-signal-safe. No SA_RESTART, so blocking
        // calls are interrupted.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
}

static TRACE_TOGGLED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_usr1(_: libc::c_int) {
    // Async-signal-safe: one atomic read-modify-write.
    TRACE_TOGGLED.fetch_xor(true, Ordering::SeqCst);
}

/// Make SIGUSR1 switch the timing trace on and off ([`trace_toggled`]): `killall -USR1 pr1sme`
/// from the console, without restarting it. SA_RESTART: nothing is interrupted.
pub fn catch_trace_toggle() {
    // SAFETY: as in `catch_termination`; the handler does one atomic operation.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_usr1 as extern "C" fn(libc::c_int) as libc::sighandler_t;
        sa.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut sa.sa_mask);
        libc::sigaction(libc::SIGUSR1, &sa, std::ptr::null_mut());
    }
}

/// True after an odd number of SIGUSR1 ([`catch_trace_toggle`]).
pub fn trace_toggled() -> bool {
    TRACE_TOGGLED.load(Ordering::SeqCst)
}

/// True once SIGTERM or SIGINT arrived.
pub fn terminated() -> bool {
    TERMINATED.load(Ordering::SeqCst)
}

/// Write every file's pending data to its disk (`sync(2)`), before the calculator restarts.
pub fn sync_files() {
    // SAFETY: `sync` takes no arguments and cannot fail.
    unsafe { libc::sync() };
}

/// Local time from the system clock and the time zone (`TZ`, else `/etc/localtime`).
pub fn local_time() -> Option<Clock> {
    // SAFETY: `time(NULL)` only returns a value.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: all-zero `tm` is valid (integers, and a null zone-name pointer).
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `localtime_r` is the thread-safe variant; both pointers are live for the call.
    if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
        return None;
    }
    Some(Clock {
        year: (tm.tm_year + 1900).clamp(0, u16::MAX as i32) as u16,
        month: (tm.tm_mon + 1) as u8,
        day: tm.tm_mday as u8,
        hour: tm.tm_hour as u8,
        minute: tm.tm_min as u8,
    })
}

/// A new pipe: (read end, write end), both close-on-exec (tests).
#[cfg(test)]
pub fn pipe() -> io::Result<(File, File)> {
    use std::os::fd::FromRawFd;
    let mut fds = [-1 as libc::c_int; 2];
    // SAFETY: `fds` is a live array of two ints that `pipe2` fills in.
    check(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) })?;
    // SAFETY: pipe2 succeeded: two open descriptors that nothing else owns.
    Ok(unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) })
}

/// Make writes to `f` fail with `WouldBlock` instead of waiting (`O_NONBLOCK` on its open file).
pub fn set_nonblocking(f: &File) -> io::Result<()> {
    // SAFETY: F_GETFL/F_SETFL on a live descriptor; no pointers.
    unsafe {
        let flags = check(libc::fcntl(f.as_raw_fd(), libc::F_GETFL))?;
        check(libc::fcntl(f.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK)).map(|_| ())
    }
}

/// Ignore SIGHUP: the log forwarder must outlive a hang-up of the console it writes to (the
/// USB serial port when its cable is pulled).
pub fn ignore_hangup() {
    // SAFETY: SIG_IGN is a valid disposition for SIGHUP; no handler code runs.
    unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
}

/// Point standard input at `/dev/null`: pr1sme never reads it, and the console (its stdin when
/// started by init) is shared with the serial shell, which must get every character typed.
pub fn detach_stdin() -> io::Result<()> {
    let null = File::open("/dev/null")?;
    // SAFETY: dup2 onto descriptor 0 from a live descriptor; `null` is closed after, 0 stays.
    check(unsafe { libc::dup2(null.as_raw_fd(), 0) }).map(|_| ())
}

/// The virtual console put in graphics mode, so the kernel's text console (fbcon) stops
/// drawing over the panel; back to text mode on drop.
pub struct GraphicsConsole(File);

impl GraphicsConsole {
    pub fn enter(tty: &File) -> io::Result<GraphicsConsole> {
        let f = tty.try_clone()?;
        // SAFETY: KDSETMODE takes an integer argument by value; nothing is written to memory.
        check(unsafe { libc::ioctl(f.as_raw_fd(), KDSETMODE as _, KD_GRAPHICS) })?;
        Ok(GraphicsConsole(f))
    }
}

impl Drop for GraphicsConsole {
    fn drop(&mut self) {
        // SAFETY: as in `enter`.
        unsafe { libc::ioctl(self.0.as_raw_fd(), KDSETMODE as _, KD_TEXT) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers_match_the_kernel_headers() {
        // EVIOCGBIT(0, 4), EVIOCGABS(ABS_X), EVIOCGNAME(128) as computed by <linux/input.h>.
        assert_eq!(ioc(IOC_READ, b'E', 0x20, 4), 0x8004_4520);
        assert_eq!(ioc(IOC_READ, b'E', 0x40, 24), 0x8018_4540);
        assert_eq!(ioc(IOC_READ, b'E', 0x06, 128), 0x8080_4506);
        // EVIOCGKEY(96): the key bitmap up to KEY_MAX.
        assert_eq!(ioc(IOC_READ, b'E', 0x18, 96), 0x8060_4518);
        // EVIOCSCLOCKID = _IOW('E', 0xa0, int).
        assert_eq!(ioc(IOC_WRITE, b'E', 0xa0, 4), 0x4004_45a0);
    }

    #[test]
    fn fix_info_has_the_kernel_size() {
        let expect = if cfg!(target_pointer_width = "32") { 68 } else { 80 };
        assert_eq!(std::mem::size_of::<FixInfo>(), expect);
    }

    #[test]
    fn local_time_is_plausible() {
        let c = local_time().expect("clock");
        assert!(c.year >= 2024 && (1..=12).contains(&c.month) && c.hour < 24);
    }

    #[test]
    fn poll_times_out_and_sees_readable_pipes() {
        let (r, mut w) = std::os::unix::net::UnixStream::pair().expect("socket pair");
        let fd = r.as_raw_fd();
        assert_eq!(poll(&[fd], Some(0)).unwrap(), Vec::<usize>::new());
        std::io::Write::write_all(&mut w, b"x").unwrap();
        assert_eq!(poll(&[fd], Some(1000)).unwrap(), [0]);
    }
}
