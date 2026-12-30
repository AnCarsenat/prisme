//! The calculator's NAND through Linux MTD, for the Pr1sme install kit (blocks 77..4095).
//!
//! Two devices, both checked when opened, refused otherwise:
//!
//! - the **read-only** whole-chip partition (`/dev/mtd0`), opened `O_RDONLY`, refused if MTD
//!   says it is writeable: every read (hashes, read-back) goes through it;
//! - the **window** partition (`/dev/mtd1`), opened for writing, refused unless it is labelled
//!   [`WINDOW_LABEL`], is exactly blocks [`WINDOW_FIRST`]..=[`WINDOW_LAST`] of the chip (offset
//!   block 77, through the chip's last block), and has the read-only device's geometry. Only two ioctls ever reach it:
//!   `MEMERASE` of one of its blocks ([`WindowMtd::erase_block`]) and `MEMWRITE` of one raw page
//!   with its spare area (`MTD_OPS_RAW`, [`WindowMtd::program_raw`]), each after checking the
//!   page or block is the window's.
//!
//! The ioctls, all of them: `MEMGETINFO`, `MEMGETBADBLOCK`, `MEMREAD` (read-only device),
//! `MEMGETINFO`, `MEMERASE`, `MEMWRITE` (window). `tools/g2/check` holds this file to that list
//! (`check_osinstall_source`). The kernel refuses any erase or program outside blocks 77..4095 on
//! its own (`CONFIG_PR1SME_NAND_WRITE_WINDOW` = 77..4095 in the Pr1sme install kit only), and never
//! erases a block its table calls bad.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::io::AsRawFd;
use std::path::Path;

use prisme_g2_backup::nand::Geometry;

use crate::flash::BlockFlash;
use crate::window::{block_in_window, in_window, WINDOW_FIRST, WINDOW_LABEL, WINDOW_LAST};

// _IOC(dir, 'M', nr, size), as in Linux's include/uapi/asm-generic/ioctl.h.
const fn ioc(dir: u32, nr: u32, size: usize) -> u32 {
    (dir << 30) | ((size as u32) << 16) | ((b'M' as u32) << 8) | nr
}
const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;

/// `struct mtd_info_user` (include/uapi/mtd/mtd-abi.h).
#[repr(C)]
#[derive(Default)]
struct MtdInfoUser {
    kind: u8,
    flags: u32,
    size: u32,
    erasesize: u32,
    writesize: u32,
    oobsize: u32,
    padding: u64,
}

/// `struct mtd_read_req_ecc_stats`.
#[repr(C)]
#[derive(Default)]
struct MtdReadReqEccStats {
    uncorrectable_errors: u32,
    corrected_bitflips: u32,
    max_bitflips: u32,
}

/// `struct mtd_read_req` (Linux 6.0+).
#[repr(C)]
#[derive(Default)]
struct MtdReadReq {
    start: u64,
    len: u64,
    ooblen: u64,
    usr_data: u64,
    usr_oob: u64,
    mode: u8,
    padding: [u8; 7],
    ecc_stats: MtdReadReqEccStats,
}

/// `struct mtd_write_req`.
#[repr(C)]
#[derive(Default)]
struct MtdWriteReq {
    start: u64,
    len: u64,
    ooblen: u64,
    usr_data: u64,
    usr_oob: u64,
    mode: u8,
    padding: [u8; 7],
}

/// `struct erase_info_user`.
#[repr(C)]
#[derive(Default)]
struct EraseInfoUser {
    start: u32,
    length: u32,
}

const _: () = assert!(std::mem::size_of::<MtdInfoUser>() == 32);
const _: () = assert!(std::mem::size_of::<MtdReadReq>() == 64);
const _: () = assert!(std::mem::size_of::<MtdWriteReq>() == 48);
const _: () = assert!(std::mem::size_of::<EraseInfoUser>() == 8);

/// `MEMGETINFO = _IOR('M', 1, struct mtd_info_user)`.
pub const MEMGETINFO: u32 = ioc(IOC_READ, 1, std::mem::size_of::<MtdInfoUser>());
/// `MEMGETBADBLOCK = _IOW('M', 11, __kernel_loff_t)`.
pub const MEMGETBADBLOCK: u32 = ioc(IOC_WRITE, 11, 8);
/// `MEMREAD = _IOWR('M', 26, struct mtd_read_req)`.
pub const MEMREAD: u32 = ioc(IOC_READ | IOC_WRITE, 26, std::mem::size_of::<MtdReadReq>());
/// `MEMERASE = _IOW('M', 2, struct erase_info_user)`.
pub const MEMERASE: u32 = ioc(IOC_WRITE, 2, std::mem::size_of::<EraseInfoUser>());
/// `MEMWRITE = _IOWR('M', 24, struct mtd_write_req)`.
pub const MEMWRITE: u32 = ioc(IOC_READ | IOC_WRITE, 24, std::mem::size_of::<MtdWriteReq>());

const MTD_NANDFLASH: u8 = 4;
const MTD_MLCNANDFLASH: u8 = 8;
/// `MTD_WRITEABLE`.
pub const MTD_WRITEABLE: u32 = 0x400;
/// `MTD_OPS_RAW`: data and spare area as stored, no ECC.
const MTD_OPS_RAW: u8 = 2;

fn ioctl<T>(fd: i32, req: u32, arg: *mut T) -> Result<i32, i32> {
    // SAFETY: `arg` points to the structure `req` expects (sizes asserted above); the fd is open.
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 {
        Err(io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO))
    } else {
        Ok(r)
    }
}

fn info(file: &File, path: &Path) -> io::Result<MtdInfoUser> {
    let mut info = MtdInfoUser::default();
    ioctl(file.as_raw_fd(), MEMGETINFO, &mut info)
        .map_err(io::Error::from_raw_os_error)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: MEMGETINFO: {e}", path.display())))?;
    if info.kind != MTD_NANDFLASH && info.kind != MTD_MLCNANDFLASH {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{}: not a NAND", path.display())));
    }
    Ok(info)
}

/// A sysfs attribute of an MTD device (`/sys/class/mtd/mtdN/ATTR`).
pub fn sysfs(path: &Path, attr: &str) -> String {
    let base = path.file_name().and_then(|s| s.to_str()).unwrap_or("mtd0");
    std::fs::read_to_string(format!("/sys/class/mtd/{base}/{attr}")).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn refuse(path: &Path, why: String) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("{}: {why}: refused", path.display()))
}

/// The two devices of the Pr1sme install.
pub struct WindowMtd {
    ro: File,
    rw: File,
    geo: Geometry,
    /// `mtd_info_user.flags` of the read-only device, then of the window.
    pub flags: (u32, u32),
}

impl WindowMtd {
    /// Open the read-only whole-chip device `ro` and the window device `rw`; refuse anything
    /// but the layout described above.
    pub fn open(ro_path: &Path, rw_path: &Path) -> io::Result<WindowMtd> {
        let ro = OpenOptions::new().read(true).open(ro_path)?;
        let ri = info(&ro, ro_path)?;
        if ri.flags & MTD_WRITEABLE != 0 {
            return Err(refuse(ro_path, format!("the whole-chip device is writeable (flags {:#x})", ri.flags)));
        }
        let geo = Geometry {
            size: u64::from(ri.size),
            erasesize: ri.erasesize,
            writesize: ri.writesize,
            oobsize: ri.oobsize,
        };
        if !geo.is_sane() || geo.blocks() <= WINDOW_FIRST || geo.blocks() > WINDOW_LAST + 1 {
            return Err(refuse(ro_path, format!("unexpected geometry {geo:?}")));
        }
        let label = sysfs(rw_path, "name");
        let offset = sysfs(rw_path, "offset");
        let want_offset = u64::from(WINDOW_FIRST) * u64::from(geo.erasesize);
        let want_size = u64::from(geo.blocks() - WINDOW_FIRST) * u64::from(geo.erasesize);
        if label != WINDOW_LABEL {
            return Err(refuse(rw_path, format!("labelled {label:?}, not {WINDOW_LABEL:?}")));
        }
        if offset.parse::<u64>().ok() != Some(want_offset) {
            return Err(refuse(rw_path, format!("at offset {offset:?}, not {want_offset} (block {WINDOW_FIRST})")));
        }
        let rw = OpenOptions::new().read(true).write(true).open(rw_path)?;
        let wi = info(&rw, rw_path)?;
        if wi.flags & MTD_WRITEABLE == 0 {
            return Err(refuse(rw_path, "the window device is not writeable".into()));
        }
        if u64::from(wi.size) != want_size
            || wi.erasesize != geo.erasesize
            || wi.writesize != geo.writesize
            || wi.oobsize != geo.oobsize
        {
            return Err(refuse(
                rw_path,
                format!(
                    "size {} (erase {}, page {}+{}), not blocks {WINDOW_FIRST}.. to the chip's end ({want_size}, {}, {}+{})",
                    wi.size, wi.erasesize, wi.writesize, wi.oobsize, geo.erasesize, geo.writesize, geo.oobsize
                ),
            ));
        }
        Ok(WindowMtd { ro, rw, geo, flags: (ri.flags, wi.flags) })
    }
}

impl BlockFlash for WindowMtd {
    fn geometry(&self) -> Geometry {
        self.geo
    }

    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {
        if !in_window(&self.geo, page)
            || page >= self.geo.blocks() * self.geo.pages_per_block()
            || out.len() != self.geo.raw_page()
        {
            return Err(libc::EINVAL);
        }
        let ws = self.geo.writesize as usize;
        let (data, oob) = out.split_at_mut(ws);
        let mut req = MtdReadReq {
            start: u64::from(page) * u64::from(self.geo.writesize),
            len: data.len() as u64,
            ooblen: oob.len() as u64,
            usr_data: data.as_mut_ptr() as usize as u64,
            usr_oob: oob.as_mut_ptr() as usize as u64,
            mode: MTD_OPS_RAW,
            ..Default::default()
        };
        ioctl(self.ro.as_raw_fd(), MEMREAD, &mut req).map(|_| ())
    }

    fn erase_block(&mut self, block: u32) -> Result<(), i32> {
        if !block_in_window(block) {
            return Err(libc::EROFS);
        }
        // The window device holds blocks WINDOW_FIRST..=WINDOW_LAST: offsets from its start.
        let mut e = EraseInfoUser { start: (block - WINDOW_FIRST) * self.geo.erasesize, length: self.geo.erasesize };
        ioctl(self.rw.as_raw_fd(), MEMERASE, &mut e).map(|_| ())
    }

    fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32> {
        if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {
            return Err(libc::EROFS);
        }
        let in_window = page - WINDOW_FIRST * self.geo.pages_per_block();
        let ws = self.geo.writesize as usize;
        let mut req = MtdWriteReq {
            start: u64::from(in_window) * u64::from(self.geo.writesize),
            len: ws as u64,
            ooblen: (raw.len() - ws) as u64,
            usr_data: raw.as_ptr() as usize as u64,
            usr_oob: raw[ws..].as_ptr() as usize as u64,
            mode: MTD_OPS_RAW,
            ..Default::default()
        };
        ioctl(self.rw.as_raw_fd(), MEMWRITE, &mut req).map(|_| ())
    }

    /// Linux's in-RAM table (built at boot from the factory markers; no flash table) calls
    /// `block` bad: it is never erased or programmed.
    fn is_bad(&mut self, block: u32) -> Result<bool, i32> {
        let mut ofs: i64 = i64::from(block) * i64::from(self.geo.erasesize);
        ioctl(self.ro.as_raw_fd(), MEMGETBADBLOCK, &mut ofs).map(|r| r > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ioctl numbers Linux's headers give (mtd-abi.h, on ARM and x86).
    #[test]
    fn ioctl_numbers() {
        assert_eq!(MEMGETINFO, 0x8020_4d01);
        assert_eq!(MEMGETBADBLOCK, 0x4008_4d0b);
        assert_eq!(MEMREAD, 0xc040_4d1a);
        assert_eq!(MEMERASE, 0x4008_4d02);
        assert_eq!(MEMWRITE, 0xc030_4d18);
    }
}
