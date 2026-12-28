//! The calculator's NAND through Linux MTD, read-only.
//!
//! The device is opened `O_RDONLY`, and refused if MTD says it is writeable (`MTD_WRITEABLE`:
//! the backup kit's partition is `read-only` in the device tree). Only three ioctls are used,
//! all of the kind mtdchar lets a read-only file descriptor make: `MEMGETINFO`,
//! `MEMGETBADBLOCK`, `MEMREAD` (raw, or through ECC). `tools/g2/check` holds this file to
//! that list (`check_nanddump_source`).

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::io::AsRawFd;
use std::path::Path;

use crate::nand::{Geometry, Nand};
use crate::proto::EccPage;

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

const _: () = assert!(std::mem::size_of::<MtdInfoUser>() == 32);
const _: () = assert!(std::mem::size_of::<MtdReadReq>() == 64);

/// `MEMGETINFO = _IOR('M', 1, struct mtd_info_user)`.
pub const MEMGETINFO: u32 = ioc(IOC_READ, 1, std::mem::size_of::<MtdInfoUser>());
/// `MEMGETBADBLOCK = _IOW('M', 11, __kernel_loff_t)`.
pub const MEMGETBADBLOCK: u32 = ioc(IOC_WRITE, 11, 8);
/// `MEMREAD = _IOWR('M', 26, struct mtd_read_req)`.
pub const MEMREAD: u32 = ioc(IOC_READ | IOC_WRITE, 26, std::mem::size_of::<MtdReadReq>());

/// `MTD_NANDFLASH`, `MTD_MLCNANDFLASH`.
const MTD_NANDFLASH: u8 = 4;
const MTD_MLCNANDFLASH: u8 = 8;
/// `MTD_WRITEABLE`.
pub const MTD_WRITEABLE: u32 = 0x400;
/// `MTD_OPS_PLACE_OOB` (through ECC), `MTD_OPS_RAW` (as stored).
const MTD_OPS_PLACE_OOB: u8 = 0;
const MTD_OPS_RAW: u8 = 2;

/// An MTD NAND device, open read-only.
pub struct Mtd {
    file: File,
    geo: Geometry,
    /// `mtd_info_user.flags`.
    pub flags: u32,
    /// `mtd_info_user.type`.
    pub kind: u8,
}

fn ioctl<T>(fd: i32, req: u32, arg: *mut T) -> Result<i32, i32> {
    // SAFETY: `arg` points to the structure `req` expects (sizes asserted above); the fd is open.
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 {
        Err(io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO))
    } else {
        Ok(r)
    }
}

impl Mtd {
    /// Open `path` read-only; refuse a writeable device or anything but a NAND.
    pub fn open(path: &Path) -> io::Result<Mtd> {
        let file = OpenOptions::new().read(true).open(path)?;
        let mut info = MtdInfoUser::default();
        ioctl(file.as_raw_fd(), MEMGETINFO, &mut info)
            .map_err(io::Error::from_raw_os_error)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: MEMGETINFO: {e}", path.display())))?;
        if info.kind != MTD_NANDFLASH && info.kind != MTD_MLCNANDFLASH {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{}: not a NAND", path.display())));
        }
        if info.flags & MTD_WRITEABLE != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{}: the MTD device is writeable (flags {:#x}): refused, the backup reads only a read-only device",
                    path.display(),
                    info.flags
                ),
            ));
        }
        let geo = Geometry {
            size: u64::from(info.size),
            erasesize: info.erasesize,
            writesize: info.writesize,
            oobsize: info.oobsize,
        };
        Ok(Mtd { file, geo, flags: info.flags, kind: info.kind })
    }

    fn read(&mut self, page: u32, data: &mut [u8], oob: Option<&mut [u8]>, mode: u8) -> (Result<i32, i32>, EccPage) {
        let mut req = MtdReadReq {
            start: u64::from(page) * u64::from(self.geo.writesize),
            len: data.len() as u64,
            usr_data: data.as_mut_ptr() as usize as u64,
            mode,
            ..Default::default()
        };
        if let Some(o) = oob {
            req.ooblen = o.len() as u64;
            req.usr_oob = o.as_mut_ptr() as usize as u64;
        }
        let r = ioctl(self.file.as_raw_fd(), MEMREAD, &mut req);
        let s = &req.ecc_stats;
        (
            r,
            EccPage {
                status: 0,
                corrected: s.corrected_bitflips,
                uncorrectable: s.uncorrectable_errors,
                max_bitflips: s.max_bitflips,
            },
        )
    }
}

impl Nand for Mtd {
    fn geometry(&self) -> Geometry {
        self.geo
    }

    fn is_bad(&mut self, block: u32) -> Result<bool, i32> {
        let mut ofs: i64 = i64::from(block) * i64::from(self.geo.erasesize);
        ioctl(self.file.as_raw_fd(), MEMGETBADBLOCK, &mut ofs).map(|r| r > 0)
    }

    fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {
        let ws = self.geo.writesize as usize;
        let (data, oob) = out.split_at_mut(ws);
        self.read(page, data, Some(oob), MTD_OPS_RAW).0.map(|_| ())
    }

    fn read_ecc(&mut self, page: u32, out: &mut [u8]) -> EccPage {
        let (r, mut e) = self.read(page, out, None, MTD_OPS_PLACE_OOB);
        e.status = match r {
            Ok(_) => 0,
            Err(errno) => errno,
        };
        e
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
    }
}
