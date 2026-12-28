//! Serial ports: set them raw (every byte as it is: no echo, no newline translation), find the
//! calculator's data port on the computer.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// Put a terminal in raw mode and drop what it had received so far.
pub fn make_raw(fd: RawFd) -> io::Result<()> {
    // SAFETY: termios is plain data; tcgetattr fills it.
    let mut t: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: valid fd and pointer.
    if unsafe { libc::tcgetattr(fd, &mut t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: valid pointer to a termios.
    unsafe { libc::cfmakeraw(&mut t) };
    t.c_cflag |= libc::CLOCAL | libc::CREAD;
    t.c_cflag &= !libc::CRTSCTS;
    t.c_cc[libc::VMIN] = 1;
    t.c_cc[libc::VTIME] = 0;
    // SAFETY: valid fd and pointer.
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: valid fd.
    unsafe { libc::tcflush(fd, libc::TCIFLUSH) };
    Ok(())
}

/// A data port: a serial device, or (tests, QEMU) a Unix socket.
pub enum Port {
    /// A terminal device.
    Tty(File),
    /// A socket.
    Socket(UnixStream),
}

impl Port {
    /// Open `path`: a socket is connected to, a terminal set raw (and taken exclusively).
    pub fn open(path: &Path) -> io::Result<Port> {
        if std::fs::metadata(path)?.file_type().is_socket() {
            return Ok(Port::Socket(UnixStream::connect(path)?));
        }
        let f = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open(path)?;
        make_raw(f.as_raw_fd())?;
        // SAFETY: valid fd; TIOCEXCL takes no argument. Other non-root programs cannot open it.
        unsafe { libc::ioctl(f.as_raw_fd(), libc::TIOCEXCL as _) };
        Ok(Port::Tty(f))
    }
}

impl Read for Port {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        match self {
            Port::Tty(f) => f.read(b),
            Port::Socket(s) => s.read(b),
        }
    }
}
impl Write for Port {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        match self {
            Port::Tty(f) => f.write(b),
            Port::Socket(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Port::Tty(f) => f.flush(),
            Port::Socket(s) => s.flush(),
        }
    }
}
impl AsRawFd for Port {
    fn as_raw_fd(&self) -> RawFd {
        match self {
            Port::Tty(f) => f.as_raw_fd(),
            Port::Socket(s) => s.as_raw_fd(),
        }
    }
}

fn read_trim(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

/// The `/dev/ttyACM*` of USB device `vid:pid` whose interface number is `iface` (two hex
/// digits): the backup kit's Linux has two serial ports, the console on interface 00 and the
/// data port on interface 02. `sys` is `/sys/class/tty` (a fake tree in tests).
pub fn find_acm(sys: &Path, vid: &str, pid: &str, iface: &str) -> Option<PathBuf> {
    let mut names: Vec<String> = std::fs::read_dir(sys)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("ttyACM"))
        .collect();
    names.sort();
    for n in names {
        let intf = match std::fs::canonicalize(sys.join(&n).join("device")) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let usb = match intf.parent() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        if read_trim(&intf.join("bInterfaceNumber")).as_deref() == Some(iface)
            && read_trim(&usb.join("idVendor")).as_deref() == Some(vid)
            && read_trim(&usb.join("idProduct")).as_deref() == Some(pid)
        {
            return Some(PathBuf::from("/dev").join(n));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_port_is_interface_02_of_the_calculator() {
        let d = std::env::temp_dir().join(format!("prisme-g2-backup-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let usb = d.join("devices/usb1/1-2");
        for (tty, intf) in [("ttyACM0", "1-2:1.0"), ("ttyACM1", "1-2:1.2")] {
            let i = usb.join(intf);
            std::fs::create_dir_all(&i).unwrap();
            let num = if intf.ends_with(".0") { "00\n" } else { "02\n" };
            std::fs::write(i.join("bInterfaceNumber"), num).unwrap();
            std::fs::create_dir_all(d.join("class").join(tty)).unwrap();
            std::os::unix::fs::symlink(&i, d.join("class").join(tty).join("device")).unwrap();
        }
        std::fs::write(usb.join("idVendor"), "0525\n").unwrap();
        std::fs::write(usb.join("idProduct"), "a4a7\n").unwrap();
        let class = d.join("class");
        assert_eq!(find_acm(&class, "0525", "a4a7", "02"), Some(PathBuf::from("/dev/ttyACM1")));
        assert_eq!(find_acm(&class, "0525", "a4a7", "00"), Some(PathBuf::from("/dev/ttyACM0")));
        assert_eq!(find_acm(&class, "15a2", "0080", "00"), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
