//! Drawing with the theme: the paper look of the built-in apps, without picking colours or fonts.

use alloc::string::String;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::Framebuffer;
use prisme_ui::font::{self, BODY, LABEL, LROW, ROW};
use prisme_ui::{System, Theme, CONTENT, HELP_H};

/// First line of the content area (just under the top bar).
pub const TOP: i32 = CONTENT.top_left.y;
/// End of the content area (where the soft keys start), exclusive.
pub const BOTTOM: i32 = CONTENT.top_left.y + CONTENT.size.height as i32;
/// Left margin of text, as in the built-in apps.
pub const LEFT: i32 = 4;
/// Right margin: right-aligned text ends here.
pub const RIGHT: i32 = prisme_ui::WIDTH_I - 4;

/// A framebuffer with the theme in hand. Every method draws in the theme's colours and in
/// Prisme Sans, so the app looks right in light and dark without naming a colour.
///
/// ```ignore
/// fn draw(&self, fb: &mut Framebuffer, sys: &System) {
///     let mut s = Screen::new(fb, sys);
///     s.clear();
///     let y = s.title("Units");
///     s.text(LEFT, y, "12 km");
/// }
/// ```
pub struct Screen<'a> {
    pub fb: &'a mut Framebuffer,
    /// The colours in use; `t.accent` for the rare highlight.
    pub t: Theme,
}

impl<'a> Screen<'a> {
    pub fn new(fb: &'a mut Framebuffer, sys: &System) -> Self {
        Screen { fb, t: sys.theme }
    }

    /// Paint the whole panel with paper (the host draws its bars over it).
    pub fn clear(&mut self) {
        let _ = self.fb.clear(self.t.paper);
    }

    /// Content text in ink, top-left at (x, y); returns the x just after it.
    pub fn text(&mut self, x: i32, y: i32, s: &str) -> i32 {
        self.text_in(x, y, s, self.t.ink)
    }

    /// Secondary text (captions, units, hints) in the muted colour.
    pub fn muted(&mut self, x: i32, y: i32, s: &str) -> i32 {
        prisme_ui::text(self.fb, s, Point::new(x, y), MonoTextStyle::new(LABEL, self.t.muted))
    }

    /// Text in any colour (pass `self.t.accent` and the like).
    pub fn text_in(&mut self, x: i32, y: i32, s: &str, c: Rgb565) -> i32 {
        prisme_ui::text(self.fb, s, Point::new(x, y), MonoTextStyle::new(BODY, c))
    }

    /// Fixed-width text (code, tables), 6 px a character.
    pub fn code(&mut self, x: i32, y: i32, s: &str) -> i32 {
        prisme_ui::text(self.fb, s, Point::new(x, y), MonoTextStyle::new(font::CODE, self.t.ink))
    }

    /// Text that ends at `right`.
    pub fn text_right(&mut self, right: i32, y: i32, s: &str) {
        self.text(right - font::width(s), y, s);
    }

    /// Text centred on the panel.
    pub fn text_centered(&mut self, y: i32, s: &str) {
        self.text((prisme_ui::WIDTH_I - font::width(s)) / 2, y, s);
    }

    /// A paragraph wrapped to `width` pixels; returns the y after its last line.
    pub fn paragraph(&mut self, x: i32, y: i32, width: i32, s: &str) -> i32 {
        let mut y = y;
        for line in font::wrap(s, width) {
            self.text(x, y, &line);
            y += ROW;
        }
        y
    }

    /// A section title at the top of the content area, with a hairline under it; returns the y
    /// where the content goes.
    pub fn title(&mut self, s: &str) -> i32 {
        self.heading(TOP + 3, s)
    }

    /// A muted heading with a hairline under it, at `y`; returns the y below it.
    pub fn heading(&mut self, y: i32, s: &str) -> i32 {
        self.muted(LEFT, y, s);
        self.hline(y + LROW + 1);
        y + LROW + 4
    }

    /// A hairline across the panel.
    pub fn hline(&mut self, y: i32) {
        self.fill(Rectangle::new(Point::new(0, y), Size::new(prisme_ui::WIDTH_I as u32, 1)), self.t.hair);
    }

    /// Fill a rectangle.
    pub fn fill(&mut self, r: Rectangle, c: Rgb565) {
        prisme_ui::fill_rect(self.fb, r, c);
    }

    /// A one-pixel frame in ink.
    pub fn frame(&mut self, r: Rectangle) {
        let _ = r.into_styled(PrimitiveStyle::with_stroke(self.t.ink, 1)).draw(self.fb);
    }

    /// One list row at `y`, [`ROW`] tall: `label` on the left, `value` right-aligned in the
    /// muted colour; inverted when `selected`, like the built-in lists.
    pub fn row(&mut self, y: i32, label: &str, value: &str, selected: bool) {
        let (ink, muted) = if selected { (self.t.sel_ink, self.t.sel_ink) } else { (self.t.ink, self.t.muted) };
        if selected {
            self.fill(Rectangle::new(Point::new(0, y), Size::new(prisme_ui::WIDTH_I as u32, ROW as u32)), self.t.sel);
        }
        let vw = font::width(value);
        let room = RIGHT - LEFT - if value.is_empty() { 0 } else { vw + 8 };
        let shown: String = label.chars().take(font::fit(label, room)).collect();
        self.text_in(LEFT, y + 1, &shown, ink);
        if !value.is_empty() {
            prisme_ui::text(self.fb, value, Point::new(RIGHT - vw, y + 1), MonoTextStyle::new(BODY, muted));
        }
    }

    /// A short line at the bottom of the content area (where the host's help line goes, so use
    /// one or the other): what just happened, "Saved".
    pub fn message(&mut self, s: &str) {
        self.bottom_line(s, self.t.muted);
    }

    /// Same, in the accent colour: something went wrong.
    pub fn error(&mut self, s: &str) {
        self.bottom_line(s, self.t.accent);
    }

    fn bottom_line(&mut self, s: &str, c: Rgb565) {
        let y = BOTTOM - HELP_H;
        self.fill(Rectangle::new(Point::new(0, y), Size::new(prisme_ui::WIDTH_I as u32, HELP_H as u32)), self.t.paper);
        prisme_ui::text(self.fb, s, Point::new(LEFT, y), MonoTextStyle::new(LABEL, c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_in_the_theme() {
        for theme in [prisme_ui::LIGHT, prisme_ui::DARK] {
            let sys = System { theme, ..System::default() };
            let mut fb = Framebuffer::new();
            let mut s = Screen::new(&mut fb, &sys);
            s.clear();
            let y = s.title("Title");
            s.row(y, "picked", "1", true);
            s.error("oops");
            assert_eq!(fb.pixel(319, 100), Some(theme.paper));
            assert_eq!(fb.pixel(0, y as u32), Some(theme.sel), "selected row");
            let bottom = BOTTOM - HELP_H;
            let accent = (0..60).flat_map(|x| (0..HELP_H).map(move |dy| (x, bottom + dy)));
            assert!(accent.into_iter().any(|(x, y)| fb.pixel(x as u32, y as u32) == Some(theme.accent)));
        }
    }
}
