//! A full-width list in the content area, numbered like every Pr1sme menu.

use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_ui::font::{self, BODY, LABEL, ROW};
use prisme_ui::menu::{self, MenuKey, MenuKeys};
use prisme_ui::System;

use crate::screen::{BOTTOM, LEFT, RIGHT, TOP};

/// What a key or tap did to a [`List`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListAction {
    /// Not for the list: the app may use it.
    None,
    /// The selection moved.
    Redraw,
    /// Line `i` was chosen: Enter, its digit or letter, or a tap on the line already selected.
    Pick(usize),
    /// Esc.
    Back,
}

/// A list of lines, each with an optional value on the right. ↑↓ move (and wrap), Enter picks,
/// the key shown in front of a line (1..9, 0, A..Z) picks it, Esc goes back. A tap selects a
/// line; a tap on the selected line picks it. It scrolls to keep the selection in view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    items: Vec<(String, String)>,
    sel: usize,
    top: i32,
    bottom: i32,
    keys: MenuKeys,
}

impl List {
    /// Lines without values.
    pub fn new<S: Into<String>>(labels: impl IntoIterator<Item = S>) -> Self {
        Self::with_values(labels.into_iter().map(|l| (l.into(), String::new())))
    }

    /// Lines as (label, value).
    pub fn with_values<S: Into<String>, V: Into<String>>(items: impl IntoIterator<Item = (S, V)>) -> Self {
        let items = items.into_iter().map(|(l, v)| (l.into(), v.into())).collect();
        List { items, sel: 0, top: TOP + 2, bottom: BOTTOM, keys: MenuKeys::default() }
    }

    /// Draw from `top` to `bottom` (pixels) instead of the whole content area.
    pub fn area(mut self, top: i32, bottom: i32) -> Self {
        self.top = top;
        self.bottom = bottom.max(top + ROW);
        self
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The selected line.
    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn select(&mut self, i: usize) {
        self.sel = i.min(self.items.len().saturating_sub(1));
    }

    pub fn label(&self, i: usize) -> &str {
        self.items.get(i).map_or("", |e| e.0.as_str())
    }

    pub fn set_label(&mut self, i: usize, label: impl Into<String>) {
        if let Some(e) = self.items.get_mut(i) {
            e.0 = label.into();
        }
    }

    pub fn value(&self, i: usize) -> &str {
        self.items.get(i).map_or("", |e| e.1.as_str())
    }

    pub fn set_value(&mut self, i: usize, value: impl Into<String>) {
        if let Some(e) = self.items.get_mut(i) {
            e.1 = value.into();
        }
    }

    /// Add a line at the end.
    pub fn push(&mut self, label: impl Into<String>, value: impl Into<String>) {
        self.items.push((label.into(), value.into()));
    }

    /// Lines that fit.
    pub fn rows(&self) -> usize {
        ((self.bottom - self.top) / ROW).max(1) as usize
    }

    fn first(&self) -> usize {
        self.sel.saturating_sub(self.rows() - 1)
    }

    pub fn handle(&mut self, ev: Event) -> ListAction {
        let n = self.items.len();
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Esc => ListAction::Back,
                Key::Up if n > 0 => {
                    self.sel = (self.sel + n - 1) % n;
                    ListAction::Redraw
                }
                Key::Down if n > 0 => {
                    self.sel = (self.sel + 1) % n;
                    ListAction::Redraw
                }
                Key::Enter if n > 0 => ListAction::Pick(self.sel),
                k => match self.keys.key(k) {
                    MenuKey::Pick(i) if i < n => {
                        self.sel = i;
                        ListAction::Pick(i)
                    }
                    MenuKey::Pick(_) => ListAction::None,
                    _ => ListAction::None,
                },
            },
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                let (x, y) = (x as i32, y as i32);
                if y < self.top || y >= self.bottom || x >= prisme_ui::WIDTH_I {
                    return ListAction::None;
                }
                let i = self.first() + ((y - self.top) / ROW) as usize;
                if i >= n {
                    ListAction::None
                } else if i == self.sel {
                    ListAction::Pick(i)
                } else {
                    self.sel = i;
                    ListAction::Redraw
                }
            }
            _ => ListAction::None,
        }
    }

    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let first = self.first();
        for (k, (label, value)) in self.items.iter().enumerate().skip(first).take(self.rows()) {
            let y = self.top + (k - first) as i32 * ROW;
            let on = k == self.sel;
            if on {
                let r = Rectangle::new(Point::new(0, y), Size::new(prisme_ui::WIDTH_I as u32, ROW as u32));
                prisme_ui::fill_rect(fb, r, t.sel);
            }
            let (ink, muted) = if on { (t.sel_ink, t.sel_ink) } else { (t.ink, t.muted) };
            if let Some(c) = menu::label(k) {
                let mut b = [0u8; 4];
                prisme_ui::text(fb, c.encode_utf8(&mut b), Point::new(LEFT, y + 2), MonoTextStyle::new(LABEL, muted));
            }
            let vw = font::width(value);
            let x = LEFT + 10;
            let room = RIGHT - x - if value.is_empty() { 0 } else { vw + 8 };
            let shown: String = label.chars().take(font::fit(label, room)).collect();
            prisme_ui::text(fb, &shown, Point::new(x, y + 1), MonoTextStyle::new(BODY, ink));
            prisme_ui::text(fb, value, Point::new(RIGHT - vw, y + 1), MonoTextStyle::new(BODY, muted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: Key) -> Event {
        Event::Key { key: k, pressed: true }
    }

    fn tap(y: u16) -> Event {
        Event::Touch { x: 50, y, phase: TouchPhase::Up }
    }

    #[test]
    fn keys_move_wrap_and_pick() {
        let mut l = List::new(["a", "b", "c"]);
        assert_eq!(l.handle(key(Key::Up)), ListAction::Redraw);
        assert_eq!(l.selected(), 2, "wraps to the end");
        assert_eq!(l.handle(key(Key::Down)), ListAction::Redraw);
        assert_eq!(l.handle(key(Key::Enter)), ListAction::Pick(0));
        assert_eq!(l.handle(key(Key::D2)), ListAction::Pick(1));
        assert_eq!(l.selected(), 1);
        assert_eq!(l.handle(key(Key::D9)), ListAction::None, "no 9th line");
        assert_eq!(l.handle(key(Key::Esc)), ListAction::Back);
    }

    #[test]
    fn a_tap_selects_then_picks() {
        let mut l = List::new(["a", "b", "c"]);
        let y = (TOP + 2 + ROW + 3) as u16; // the second line
        assert_eq!(l.handle(tap(y)), ListAction::Redraw);
        assert_eq!(l.handle(tap(y)), ListAction::Pick(1));
        assert_eq!(l.handle(tap((TOP + 2 + 5 * ROW) as u16)), ListAction::None, "below the lines");
    }

    #[test]
    fn scrolls_to_the_selection() {
        let mut l = List::new((0..40).map(|i| alloc::format!("line {i}"))).area(TOP, TOP + 3 * ROW);
        assert_eq!(l.rows(), 3);
        l.select(10);
        assert_eq!(l.first(), 8);
        let y = (TOP + 2 * ROW + 1) as u16; // last row shown: the selected line
        assert_eq!(l.handle(tap(y)), ListAction::Pick(10));
        l.set_value(10, "x");
        assert_eq!(l.value(10), "x");
        let mut fb = Framebuffer::new();
        l.draw(&mut fb, &System::default());
    }
}
