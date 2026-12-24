//! The soft-key menu: six touch buttons along the bottom, as on the HP Prime.

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Framebuffer, HEIGHT, WIDTH};

use crate::font::{LABEL, LH, SMALL};
use crate::{fill, text, text_width, Theme, SOFT_H};

/// Width of one soft key. 6 × 53 = 318; the last key takes the remaining 2 px.
pub const KEY_W: i32 = 53;
const TOP: i32 = HEIGHT as i32 - SOFT_H;

/// Draw the menu. `pressed` highlights a key while the finger is on it.
pub fn draw(fb: &mut Framebuffer, t: &Theme, labels: &[&str; 6], pressed: Option<usize>) {
    draw_keys(fb, t, labels, pressed, false);
}

/// Draw the menu armed for the keyboard (Shift+Menu): each key that does something carries its
/// number, 1 to 6, the digit that presses it; `sel` is the one Enter presses.
pub fn draw_numbered(fb: &mut Framebuffer, t: &Theme, labels: &[&str; 6], sel: Option<usize>) {
    draw_keys(fb, t, labels, sel, true);
}

fn draw_keys(fb: &mut Framebuffer, t: &Theme, labels: &[&str; 6], pressed: Option<usize>, numbered: bool) {
    fill(fb, Rectangle::new(Point::new(0, TOP), Size::new(WIDTH, SOFT_H as u32)), t.paper);
    let hair = PrimitiveStyle::with_stroke(t.hair, 1);
    let _ = Line::new(Point::new(0, TOP), Point::new(WIDTH as i32 - 1, TOP)).into_styled(hair).draw(fb);
    for (i, label) in labels.iter().enumerate() {
        let x = i as i32 * KEY_W;
        let w = if i == 5 { WIDTH as i32 - x } else { KEY_W };
        let on = pressed == Some(i);
        if on {
            fill(fb, Rectangle::new(Point::new(x, TOP + 1), Size::new(w as u32, SOFT_H as u32 - 1)), t.sel);
        }
        if i > 0 {
            let _ = Line::new(Point::new(x, TOP + 3), Point::new(x, TOP + SOFT_H - 4)).into_styled(hair).draw(fb);
        }
        // A label starting with '>' is a menu button (it opens a menu), as HP OS tells them
        // apart from command buttons: a small mark in the corner.
        let (label, menu) = match label.strip_prefix('>') {
            Some(l) => (l, true),
            None => (*label, false),
        };
        if !label.is_empty() {
            let ink = if on { t.sel_ink } else { t.ink };
            let st = MonoTextStyle::new(LABEL, ink);
            // Numbered: the digit in the left corner, the label centred in what is left.
            let (lx, lw) = if numbered { (x + 8, w - 9) } else { (x, w) };
            if numbered {
                let n = [b'1' + i as u8];
                let digit = core::str::from_utf8(&n).unwrap_or("");
                let num = MonoTextStyle::new(SMALL, if on { t.sel_ink } else { t.accent });
                text(fb, digit, Point::new(x + 3, TOP + 2), num);
            }
            let tw = text_width(label, st).min(lw - 4);
            text(fb, label, Point::new(lx + (lw - tw) / 2, TOP + (SOFT_H - LH) / 2 + 1), st);
            if menu {
                for k in 0..3 {
                    fill(fb, Rectangle::new(Point::new(x + w - 8 + k, TOP + 3 + k), Size::new(1, 3 - k as u32)), ink);
                }
            }
        }
    }
}

/// Which soft key is at (x, y), if the point is on the menu.
pub fn hit(x: u16, y: u16) -> Option<usize> {
    ((y as i32) >= TOP).then(|| ((x as i32) / KEY_W).min(5) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test() {
        assert_eq!(hit(0, 239), Some(0));
        assert_eq!(hit(60, 225), Some(1));
        assert_eq!(hit(319, 230), Some(5));
        assert_eq!(hit(100, 200), None);
    }
}
