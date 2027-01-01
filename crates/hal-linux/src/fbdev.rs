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

/// RGB565 → framebuffer pixel by table: the value is `red[p >> 11] | green[(p >> 5) & 63] |
/// blue[p & 31]`, exactly [`PixelFormat::convert`], for any format, from 512 bytes that stay in
/// the cache (the conversion was the costliest part of a frame on the G2's Cortex-A7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converter {
    red: [u32; 32],
    green: [u32; 64],
    blue: [u32; 32],
}

impl Converter {
    pub fn new(f: &PixelFormat) -> Converter {
        let mut c = Converter { red: [0; 32], green: [0; 64], blue: [0; 32] };
        for (i, v) in c.red.iter_mut().enumerate() {
            *v = f.convert((i as u16) << 11);
        }
        for (i, v) in c.green.iter_mut().enumerate() {
            *v = f.convert((i as u16) << 5);
        }
        for (i, v) in c.blue.iter_mut().enumerate() {
            *v = f.convert(i as u16);
        }
        c
    }

    #[inline(always)]
    pub fn pixel(&self, p: u16) -> u32 {
        self.red[(p >> 11) as usize] | self.green[((p >> 5) & 63) as usize] | self.blue[(p & 31) as usize]
    }
}

/// Copy the 320×240 back buffer `src` into the framebuffer memory `dst` (little-endian pixels,
/// as on ARM and x86). `dst` must be at least [`Layout::needed`] long.
pub fn blit(src: &[u16], dst: &mut [u8], l: &Layout) {
    Blitter::new(*l).show(src, dst);
}

/// Copies frames into a framebuffer, writing only what changed since the last one: a row equal
/// to the one shown is skipped, a changed row is written from its first to its last changed
/// pixel. Rows are converted in a small buffer in cached memory, then copied to the
/// framebuffer in one go (the mapping is uncached, write-combined memory).
#[derive(Clone, Debug)]
pub struct Blitter {
    layout: Layout,
    conv: Converter,
    /// The frame last written; `None`: the framebuffer's content is unknown (write it all).
    shown: Option<alloc::vec::Vec<u16>>,
    row: alloc::vec::Vec<u8>,
}

impl Blitter {
    pub fn new(layout: Layout) -> Blitter {
        let w = WIDTH.min(layout.xres) as usize;
        Blitter {
            conv: Converter::new(&layout.format),
            layout,
            shown: None,
            row: alloc::vec![0; w * layout.format.bytes],
        }
    }

    /// Forget what the framebuffer shows: the next frame is written whole.
    pub fn invalidate(&mut self) {
        self.shown = None;
    }

    /// Write `src` (320×240) into `dst`; returns how many rows were written.
    pub fn show(&mut self, src: &[u16], dst: &mut [u8]) -> usize {
        let l = self.layout;
        let w = WIDTH.min(l.xres) as usize;
        let h = HEIGHT.min(l.yres) as usize;
        let bpp = l.format.bytes;
        let mut written = 0;
        for y in 0..h {
            let row = &src[y * WIDTH as usize..][..w];
            // The changed span of this row: all of it without a previous frame.
            let (a, b) = match &self.shown {
                Some(prev) => {
                    let old = &prev[y * WIDTH as usize..][..w];
                    if same(old, row) {
                        continue;
                    }
                    let a = row.iter().zip(old).position(|(n, o)| n != o).unwrap_or(0);
                    let b = w - row.iter().rev().zip(old.iter().rev()).position(|(n, o)| n != o).unwrap_or(0);
                    (a, b)
                }
                None => (0, w),
            };
            let stage = &mut self.row[..(b - a) * bpp];
            let pixels = &row[a..b];
            match bpp {
                2 if l.format == PixelFormat::RGB565 => {
                    for (d, s) in stage.chunks_exact_mut(2).zip(pixels) {
                        d.copy_from_slice(&s.to_le_bytes());
                    }
                }
                4 => {
                    for (d, s) in stage.chunks_exact_mut(4).zip(pixels) {
                        d.copy_from_slice(&self.conv.pixel(*s).to_le_bytes());
                    }
                }
                _ => {
                    for (d, s) in stage.chunks_exact_mut(bpp).zip(pixels) {
                        d.copy_from_slice(&self.conv.pixel(*s).to_le_bytes()[..bpp]);
                    }
                }
            }
            let at = l.start + y * l.line_length + a * bpp;
            dst[at..at + stage.len()].copy_from_slice(stage);
            written += 1;
        }
        match &mut self.shown {
            Some(prev) => prev.copy_from_slice(src),
            None => self.shown = Some(src.to_vec()),
        }
        written
    }
}

/// Whether two rows of pixels are equal. Not `==`, which calls `memcmp`, and musl's (the
/// device's libc) compares byte by byte: that made the unchanged rows of every frame cost
/// about as much as converting the whole frame.
fn same(a: &[u16], b: &[u16]) -> bool {
    // Branch-free over the row (a row is 320 pixels: no early exit is worth its branches).
    // Two pixels per step, as one 32-bit word.
    let word = |c: &[u16]| c[0] as u32 | (c[1] as u32) << 16;
    let (pa, pb) = (a.chunks_exact(2), b.chunks_exact(2));
    let tail = pa.remainder() == pb.remainder();
    a.len() == b.len() && tail && pa.zip(pb).fold(0u32, |d, (x, y)| d | (word(x) ^ word(y))) == 0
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
        blitter: Blitter,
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
            Ok(Display { _file: file, map, layout, blitter: Blitter::new(layout) })
        }

        pub fn layout(&self) -> &Layout {
            &self.layout
        }

        /// Show a frame; returns how many rows changed ([`Blitter`]).
        pub fn show(&mut self, pixels: &[u16]) -> usize {
            self.blitter.show(pixels, self.map.bytes())
        }

        /// The next frame is written whole (something else may have drawn on the screen).
        pub fn invalidate(&mut self) {
            self.blitter.invalidate();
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
    fn rows_compare_without_memcmp() {
        let a: Vec<u16> = (0..320).collect();
        let mut b = a.clone();
        assert!(same(&a, &b));
        for i in [0, 7, 8, 315, 319] {
            b[i] ^= 1;
            assert!(!same(&a, &b), "a change at {i}");
            b[i] ^= 1;
        }
        assert!(same(&a[..13], &b[..13]) && !same(&a[..13], &b[..12]));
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
    fn the_table_converts_like_convert() {
        for f in [
            PixelFormat { bytes: 4, red: (16, 8), green: (8, 8), blue: (0, 8) },
            PixelFormat { bytes: 2, red: (0, 5), green: (5, 6), blue: (11, 5) },
            PixelFormat { bytes: 3, red: (0, 8), green: (8, 8), blue: (16, 8) },
            PixelFormat::RGB565,
        ] {
            let c = Converter::new(&f);
            for p in 0..=u16::MAX {
                assert_eq!(c.pixel(p), f.convert(p), "{f:?} {p:#x}");
            }
        }
    }

    #[test]
    fn only_changed_rows_and_spans_are_written() {
        let f = PixelFormat { bytes: 4, red: (16, 8), green: (8, 8), blue: (0, 8) };
        let l = Layout { format: f, line_length: 1280, start: 0, xres: 320, yres: 240 };
        let mut b = Blitter::new(l);
        let mut src = panel(|x, y| (x * 7 + y * 13) as u16);
        let mut dst = vec![0; l.needed()];
        assert_eq!(b.show(&src, &mut dst), 240, "the first frame is written whole");
        let mut whole = vec![0; l.needed()];
        blit(&src, &mut whole, &l);
        assert_eq!(dst, whole);
        assert_eq!(b.show(&src, &mut dst), 0, "nothing changed");
        // Two pixels of row 10 change: only that span is written (poison outside it).
        src[10 * 320 + 5] = 0xffff;
        src[10 * 320 + 9] = 0x001f;
        dst[10 * 1280 + 4 * 4] = 0x5a; // pixel 4, left of the span
        dst[10 * 1280 + 10 * 4] = 0x5a; // pixel 10, right of it
        assert_eq!(b.show(&src, &mut dst), 1);
        assert_eq!(&dst[10 * 1280 + 5 * 4..][..4], &[0xff, 0xff, 0xff, 0]);
        assert_eq!(&dst[10 * 1280 + 9 * 4..][..4], &[0xff, 0, 0, 0]);
        assert_eq!(dst[10 * 1280 + 4 * 4], 0x5a, "left of the changed span: not rewritten");
        assert_eq!(dst[10 * 1280 + 10 * 4], 0x5a, "right of it: not rewritten");
        b.invalidate();
        assert_eq!(b.show(&src, &mut dst), 240, "after invalidate: whole again");
        blit(&src, &mut whole, &l);
        assert_eq!(dst, whole);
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
