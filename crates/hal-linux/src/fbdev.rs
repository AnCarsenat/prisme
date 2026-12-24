//! The Linux framebuffer (`/dev/fb0`): pixel formats and the copy from the 320×240 RGB565 back
//! buffer, and (on Linux) the mapped device.
//!
//! The panel picture is drawn at the top-left of the visible area. A framebuffer larger than
//! 320×240 (QEMU, a desktop) keeps the rest as it was; a smaller one shows the top-left part.
//! The G2's own framebuffer is 320×240, XRGB8888 under the known Linux port (the panel bus is
//! 8-bit serial RGB), so the 16-, 24- and 32-bit formats are all handled from the bitfields the
//! driver reports.

use prisme_hal::{HEIGHT, WIDTH};

/// One colour channel in a framebuffer pixel (`struct fb_bitfield`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Bitfield {
    pub offset: u32,
    pub length: u32,
    pub msb_right: u32,
}

/// `struct fb_var_screeninfo` (`include/uapi/linux/fb.h`): 40 `u32`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct VarInfo {
    pub xres: u32,
    pub yres: u32,
    pub xres_virtual: u32,
    pub yres_virtual: u32,
    pub xoffset: u32,
    pub yoffset: u32,
    pub bits_per_pixel: u32,
    pub grayscale: u32,
    pub red: Bitfield,
    pub green: Bitfield,
    pub blue: Bitfield,
    pub transp: Bitfield,
    pub nonstd: u32,
    pub activate: u32,
    pub height: u32,
    pub width: u32,
    pub accel_flags: u32,
    pub timing: [u32; 11],
    pub reserved: [u32; 4],
}

/// How a framebuffer stores a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat {
    /// Bytes per pixel: 2, 3 or 4.
    pub bytes: usize,
    pub red: (u32, u32),
    pub green: (u32, u32),
    pub blue: (u32, u32),
}

impl PixelFormat {
    /// Plain RGB565, as the back buffer: rows are copied as they are.
    pub const RGB565: PixelFormat = PixelFormat { bytes: 2, red: (11, 5), green: (5, 6), blue: (0, 5) };

    /// The format a driver reports, if we can draw it (true colour, 16/24/32 bpp, channels of
    /// 1..=8 bits inside the pixel).
    pub fn from_var(v: &VarInfo) -> Result<PixelFormat, alloc::string::String> {
        let bytes = match v.bits_per_pixel {
            16 => 2,
            24 => 3,
            32 => 4,
            n => return Err(alloc::format!("unsupported framebuffer depth: {n} bits per pixel")),
        };
        let ch = |b: Bitfield| (b.offset, b.length);
        let f = PixelFormat { bytes, red: ch(v.red), green: ch(v.green), blue: ch(v.blue) };
        for (o, l) in [f.red, f.green, f.blue] {
            if l == 0 || l > 8 || o + l > v.bits_per_pixel {
                return Err(alloc::format!(
                    "unsupported framebuffer format: {} bpp, red {:?} green {:?} blue {:?}",
                    v.bits_per_pixel,
                    f.red,
                    f.green,
                    f.blue
                ));
            }
        }
        Ok(f)
    }

    /// The framebuffer value for one RGB565 pixel.
    pub fn convert(&self, p: u16) -> u32 {
        let [r, g, b] = prisme_hal::rgb565_to_rgb888(p);
        let put = |c: u8, (off, len): (u32, u32)| ((c as u32) >> (8 - len)) << off;
        put(r, self.red) | put(g, self.green) | put(b, self.blue)
    }
}

/// Where the panel picture goes in a mapped framebuffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub format: PixelFormat,
    /// Bytes per framebuffer row.
    pub line_length: usize,
    /// Byte offset of the visible area's top-left pixel (panning).
    pub start: usize,
    /// Visible size.
    pub xres: u32,
    pub yres: u32,
}

impl Layout {
    /// Bytes of the mapping this layout writes to.
    pub fn needed(&self) -> usize {
        let h = HEIGHT.min(self.yres) as usize;
        let w = WIDTH.min(self.xres) as usize;
        if h == 0 || w == 0 {
            return 0;
        }
        self.start + (h - 1) * self.line_length + w * self.format.bytes
    }
}

/// Copy the 320×240 back buffer `src` into the framebuffer memory `dst` (little-endian pixels,
/// as on ARM and x86). `dst` must be at least [`Layout::needed`] long.
pub fn blit(src: &[u16], dst: &mut [u8], l: &Layout) {
    let w = WIDTH.min(l.xres) as usize;
    let h = HEIGHT.min(l.yres) as usize;
    let bpp = l.format.bytes;
    for y in 0..h {
        let row = &src[y * WIDTH as usize..][..w];
        let out = &mut dst[l.start + y * l.line_length..][..w * bpp];
        if l.format == PixelFormat::RGB565 {
            for (d, s) in out.chunks_exact_mut(2).zip(row) {
                d.copy_from_slice(&s.to_le_bytes());
            }
        } else {
            for (d, s) in out.chunks_exact_mut(bpp).zip(row) {
                d.copy_from_slice(&l.format.convert(*s).to_le_bytes()[..bpp]);
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use dev::Display;

#[cfg(target_os = "linux")]
mod dev {
    use super::*;
    use crate::sys::{self, Mapping};
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::path::Path;

    /// An open, mapped framebuffer device.
    pub struct Display {
        _file: File,
        map: Mapping,
        layout: Layout,
    }

    impl Display {
        pub fn open(path: &Path) -> io::Result<Display> {
            let file = OpenOptions::new().read(true).write(true).open(path)?;
            let var = sys::fb_var(&file)?;
            let fix = sys::fb_fix(&file)?;
            let format = PixelFormat::from_var(&var).map_err(io::Error::other)?;
            let line_length = fix.line_length as usize;
            let layout = Layout {
                format,
                line_length,
                start: var.yoffset as usize * line_length + var.xoffset as usize * format.bytes,
                xres: var.xres,
                yres: var.yres,
            };
            let len = if fix.smem_len > 0 {
                fix.smem_len as usize
            } else {
                line_length * var.yres_virtual.max(var.yres) as usize
            };
            if layout.needed() > len {
                return Err(io::Error::other("framebuffer smaller than its reported geometry"));
            }
            let map = Mapping::new(&file, len)?;
            Ok(Display { _file: file, map, layout })
        }

        pub fn layout(&self) -> &Layout {
            &self.layout
        }

        pub fn show(&mut self, pixels: &[u16]) {
            blit(pixels, self.map.bytes(), &self.layout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    fn var(bpp: u32, r: (u32, u32), g: (u32, u32), b: (u32, u32)) -> VarInfo {
        let bf = |(offset, length)| Bitfield { offset, length, msb_right: 0 };
        VarInfo { bits_per_pixel: bpp, red: bf(r), green: bf(g), blue: bf(b), ..VarInfo::default() }
    }

    #[test]
    fn var_info_has_the_kernel_size() {
        assert_eq!(core::mem::size_of::<VarInfo>(), 160);
    }

    #[test]
    fn formats_from_the_driver() {
        assert_eq!(PixelFormat::from_var(&var(16, (11, 5), (5, 6), (0, 5))), Ok(PixelFormat::RGB565));
        let xrgb = PixelFormat::from_var(&var(32, (16, 8), (8, 8), (0, 8))).unwrap();
        assert_eq!(xrgb.bytes, 4);
        assert!(PixelFormat::from_var(&var(8, (0, 3), (3, 3), (6, 2))).is_err());
        assert!(PixelFormat::from_var(&var(16, (11, 5), (5, 6), (0, 0))).is_err());
        assert!(PixelFormat::from_var(&var(16, (12, 5), (5, 6), (0, 5))).is_err());
    }

    #[test]
    fn conversions() {
        let xrgb = PixelFormat { bytes: 4, red: (16, 8), green: (8, 8), blue: (0, 8) };
        assert_eq!(xrgb.convert(0xffff), 0x00ff_ffff);
        assert_eq!(xrgb.convert(0xf800), 0x00ff_0000);
        assert_eq!(xrgb.convert(0x07e0), 0x0000_ff00);
        assert_eq!(xrgb.convert(0x001f), 0x0000_00ff);
        let bgr565 = PixelFormat { bytes: 2, red: (0, 5), green: (5, 6), blue: (11, 5) };
        assert_eq!(bgr565.convert(0xf800), 0x001f);
        assert_eq!(PixelFormat::RGB565.convert(0x1234), 0x1234);
    }

    fn panel(f: impl Fn(usize, usize) -> u16) -> Vec<u16> {
        (0..(WIDTH * HEIGHT) as usize).map(|i| f(i % WIDTH as usize, i / WIDTH as usize)).collect()
    }

    #[test]
    fn rgb565_rows_honour_line_length_and_offset() {
        let src = panel(|x, y| (y * 320 + x) as u16 ^ 0x5a5a);
        let l = Layout { format: PixelFormat::RGB565, line_length: 700, start: 10, xres: 340, yres: 250 };
        let mut dst = vec![0xEE; l.needed() + 5];
        blit(&src, &mut dst, &l);
        let px = |x: usize, y: usize| u16::from_le_bytes([dst[10 + y * 700 + 2 * x], dst[11 + y * 700 + 2 * x]]);
        for (x, y) in [(0, 0), (319, 0), (5, 239), (319, 239)] {
            assert_eq!(px(x, y), src[y * 320 + x]);
        }
        assert_eq!(dst[10 + 640], 0xEE, "past the panel width: untouched");
        assert_eq!(dst[0], 0xEE, "before the visible start: untouched");
    }

    #[test]
    fn xrgb8888_and_a_smaller_screen() {
        let src = panel(|x, _| if x == 0 { 0xffff } else { 0xf800 });
        let f = PixelFormat { bytes: 4, red: (16, 8), green: (8, 8), blue: (0, 8) };
        let l = Layout { format: f, line_length: 1280, start: 0, xres: 320, yres: 200 };
        assert_eq!(l.needed(), 199 * 1280 + 1280);
        let mut dst = vec![0; l.needed()];
        blit(&src, &mut dst, &l);
        assert_eq!(&dst[..8], &[0xff, 0xff, 0xff, 0, 0, 0, 0xff, 0]);
        assert_eq!(&dst[199 * 1280 + 4..][..4], &[0, 0, 0xff, 0]);
    }

    #[test]
    fn rgb888_packs_three_bytes() {
        let src = panel(|_, _| 0x001f);
        let f = PixelFormat { bytes: 3, red: (16, 8), green: (8, 8), blue: (0, 8) };
        let l = Layout { format: f, line_length: 960, start: 0, xres: 320, yres: 240 };
        let mut dst = vec![0; l.needed()];
        blit(&src, &mut dst, &l);
        assert_eq!(&dst[..6], &[0xff, 0, 0, 0xff, 0, 0]);
    }
}
