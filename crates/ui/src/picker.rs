//! A small numbered list that pops up over an app (the Vars key's menu): ↑↓ or a digit choose,
//! Enter or a tap picks, Esc closes.

use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase, HEIGHT};

use crate::font::{BODY, CW, LABEL, LROW, ROW};
use crate::{fill, text, System, BAR_H, SOFT_H, WIDTH_I};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    None,
    Redraw,
    Close,
    /// The text to insert.
    Insert(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    title: String,
    /// (shown, inserted)
    items: Vec<(String, String)>,
    /// Shown when there is nothing to pick.
    empty: String,
    sel: usize,
    keys: crate::menu::MenuKeys,
}

const SHOWN: usize = ((HEIGHT as i32 - SOFT_H - BAR_H - 30) / ROW) as usize;

impl Picker {
    pub fn new(title: &str, items: Vec<(String, String)>, empty: &str) -> Self {
        Picker { title: title.into(), items, empty: empty.into(), sel: 0, keys: Default::default() }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn first(&self) -> usize {
        self.sel.saturating_sub(SHOWN - 1)
    }

    fn rect(&self) -> Rectangle {
        let longest = self.items.iter().map(|(s, _)| s.chars().count()).max().unwrap_or(0) as i32;
        let lw = crate::font::LW;
        let w = (longest * CW + 24)
            .max(self.title.len() as i32 * lw + 12)
            .max(if self.items.is_empty() { self.empty.len() as i32 * lw + 12 } else { 0 })
            .min(WIDTH_I - 8);
        let rows = self.items.len().clamp(1, SHOWN) as i32;
        let h = LROW + 4 + rows * ROW + 2;
        Rectangle::new(Point::new(4, BAR_H + 4), Size::new(w as u32, h as u32))
    }

    pub fn handle(&mut self, ev: Event) -> Picked {
        let n = self.items.len();
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Esc | Key::Vars => Picked::Close,
                Key::Up if n > 0 => {
                    self.sel = (self.sel + n - 1) % n;
                    Picked::Redraw
                }
                Key::Down if n > 0 => {
                    self.sel = (self.sel + 1) % n;
                    Picked::Redraw
                }
                Key::Enter if n > 0 => Picked::Insert(self.items[self.sel].1.clone()),
                k => match self.keys.key(k) {
                    crate::menu::MenuKey::Pick(i) if i < n => Picked::Insert(self.items[i].1.clone()),
                    _ => Picked::None,
                },
            },
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                let r = self.rect();
                if !r.contains(Point::new(x as i32, y as i32)) {
                    return Picked::Close;
                }
                let row = (y as i32 - r.top_left.y - LROW - 4) / ROW;
                let i = self.first() + row.max(0) as usize;
                if row >= 0 && i < n {
                    Picked::Insert(self.items[i].1.clone())
                } else {
                    Picked::None
                }
            }
            _ => Picked::None,
        }
    }

    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let r = self.rect();
        fill(fb, r, t.paper);
        let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
        let x = r.top_left.x;
        text(fb, &self.title, Point::new(x + 4, r.top_left.y + 2), MonoTextStyle::new(LABEL, t.muted));
        let top = r.top_left.y + LROW + 4;
        if self.items.is_empty() {
            text(fb, &self.empty, Point::new(x + 4, top + 1), MonoTextStyle::new(LABEL, t.muted));
            return;
        }
        let first = self.first();
        for (k, (label, _)) in self.items.iter().enumerate().skip(first).take(SHOWN) {
            let y = top + (k - first) as i32 * ROW;
            let on = k == self.sel;
            if on {
                fill(fb, Rectangle::new(Point::new(x + 1, y), Size::new(r.size.width - 2, ROW as u32)), t.sel);
            }
            let ink = if on { t.sel_ink } else { t.ink };
            if let Some(c) = crate::menu::label(k) {
                text(fb, &alloc::format!("{c}"), Point::new(x + 3, y + 2), MonoTextStyle::new(LABEL, ink));
            }
            let st = MonoTextStyle::new(BODY, ink);
            let max = ((r.size.width as i32 - 16) / CW) as usize;
            let shown: String = label.chars().take(max).collect();
            text(fb, &shown, Point::new(x + 12, y + 1), st);
        }
    }
}
