use alloc::vec;
use alloc::vec::Vec;
use core::convert::Infallible;

use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use crate::{HEIGHT, WIDTH};

/// 320×240 RGB565 back buffer, row-major, one `u16` per pixel.
#[derive(Clone, PartialEq, Eq)]
pub struct Framebuffer {
    pixels: Vec<u16>,
}

impl Default for Framebuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for Framebuffer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Framebuffer({WIDTH}x{HEIGHT})")
    }
}

impl Framebuffer {
    pub fn new() -> Self {
        Self { pixels: vec![0; (WIDTH * HEIGHT) as usize] }
    }

    /// Raw RGB565 pixels, row-major.
    pub fn pixels(&self) -> &[u16] {
        &self.pixels
    }

    /// Raw RGB565 pixels, row-major, to write a whole image at once (a frame from another
    /// program: `prisme-external`).
    pub fn pixels_mut(&mut self) -> &mut [u16] {
        &mut self.pixels
    }

    /// Pixel at (x, y), `None` outside the panel.
    pub fn pixel(&self, x: u32, y: u32) -> Option<Rgb565> {
        (x < WIDTH && y < HEIGHT).then(|| RawU16::new(self.pixels[(y * WIDTH + x) as usize]).into())
    }

    /// The pixels as 8-bit RGB triples (for windows and PNG files).
    pub fn to_rgb888(&self) -> Vec<[u8; 3]> {
        self.pixels.iter().map(|&p| rgb565_to_rgb888(p)).collect()
    }
}

/// Expand an RGB565 value to 8 bits per channel, replicating high bits so white stays white.
pub fn rgb565_to_rgb888(p: u16) -> [u8; 3] {
    let r = ((p >> 11) & 0x1f) as u8;
    let g = ((p >> 5) & 0x3f) as u8;
    let b = (p & 0x1f) as u8;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

impl OriginDimensions for Framebuffer {
    fn size(&self) -> Size {
        Size::new(WIDTH, HEIGHT)
    }
}

impl DrawTarget for Framebuffer {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(p, color) in pixels {
            if p.x >= 0 && p.y >= 0 && (p.x as u32) < WIDTH && (p.y as u32) < HEIGHT {
                self.pixels[(p.y as u32 * WIDTH + p.x as u32) as usize] = RawU16::from(color).into_inner();
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        let area = area.intersection(&self.bounding_box());
        let Some(bottom_right) = area.bottom_right() else { return Ok(()) };
        let raw = RawU16::from(color).into_inner();
        for y in area.top_left.y..=bottom_right.y {
            let row = (y as u32 * WIDTH) as usize;
            self.pixels[row + area.top_left.x as usize..=row + bottom_right.x as usize].fill(raw);
        }
        Ok(())
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        self.pixels.fill(RawU16::from(color).into_inner());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_graphics::primitives::PrimitiveStyle;

    #[test]
    fn clear_and_read_back() {
        let mut fb = Framebuffer::new();
        fb.clear(Rgb565::RED).unwrap();
        assert_eq!(fb.pixel(0, 0), Some(Rgb565::RED));
        assert_eq!(fb.pixel(WIDTH - 1, HEIGHT - 1), Some(Rgb565::RED));
        assert_eq!(fb.pixel(WIDTH, 0), None);
    }

    #[test]
    fn fill_is_clipped_to_the_panel() {
        let mut fb = Framebuffer::new();
        Rectangle::new(Point::new(300, 230), Size::new(100, 100))
            .into_styled(PrimitiveStyle::with_fill(Rgb565::GREEN))
            .draw(&mut fb)
            .unwrap();
        assert_eq!(fb.pixel(319, 239), Some(Rgb565::GREEN));
        assert_eq!(fb.pixel(299, 239), Some(Rgb565::BLACK));
    }

    #[test]
    fn white_expands_to_full_white() {
        assert_eq!(rgb565_to_rgb888(0xffff), [255, 255, 255]);
        assert_eq!(rgb565_to_rgb888(0), [0, 0, 0]);
    }
}
