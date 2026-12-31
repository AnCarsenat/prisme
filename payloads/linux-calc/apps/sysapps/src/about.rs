//! About: what this is, versions, licences and credits. ↑↓ or drag scroll, Esc back.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use prisme_hal::{BootSource, Event, Framebuffer, Key, TouchPhase};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::{icons, text, App, AppAction, System, CONTENT};

const LINE: i32 = prisme_ui::font::LROW + 1;
/// The line of [`About::lines`] that says where Pr1sme runs from ([`where_from`]).
const WHERE_LINE: usize = 2;

/// Where Pr1sme runs from, for the boot source ([`System::boot`]).
pub fn where_from(boot: BootSource) -> &'static str {
    match boot {
        BootSource::Ram => "Runs from RAM, next to HP OS.",
        BootSource::Nand => "Installed in the NAND, in place of HP OS.",
        BootSource::Unknown => "Runs from RAM.",
    }
}

pub struct About {
    lines: Vec<String>,
    scroll: usize,
    drag: Option<u16>,
}

impl About {
    pub fn new(cas_engine: &str) -> Self {
        let lines = [
            format!("Pr1sme {}  (prisme)", env!("CARGO_PKG_VERSION")),
            "Open firmware for the HP Prime G2.".into(),
            String::new(), // where it runs from: [`where_from`], at draw time
            String::new(),
            format!("CAS engine: {cas_engine}"),
            "Licence: GPL-3.0-or-later".into(),
            "Source: github.com/AnCarsenat/prisme".into(),
            String::new(),
            "Built with".into(),
            "  Giac/Xcas, B. Parisse and R. De Graeve".into(),
            "    (GPL-3.0), the CAS engine".into(),
            "  embedded-graphics (MIT / Apache-2.0)".into(),
            "  Rust".into(),
            String::new(),
            "Not affiliated with or endorsed by HP.".into(),
            "HP Prime is a trademark of HP Inc.".into(),
        ]
        .into_iter()
        .collect();
        Self { lines, scroll: 0, drag: None }
    }

    /// The text shown for `sys`, for tests.
    pub fn lines(&self, sys: &System) -> Vec<String> {
        (0..self.lines.len()).map(|i| self.line(i, sys).into()).collect()
    }

    fn line<'a>(&'a self, i: usize, sys: &System) -> &'a str {
        if i == WHERE_LINE {
            where_from(sys.boot)
        } else {
            &self.lines[i]
        }
    }

    fn rows() -> usize {
        ((CONTENT.size.height as i32 - 34) / LINE) as usize
    }

    fn max_scroll(&self) -> usize {
        self.lines.len().saturating_sub(Self::rows())
    }
}

impl App for About {
    fn name(&self) -> &str {
        "About"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        ["", "", "", "", "", "back"]
    }

    fn handle(&mut self, ev: Event, _: &mut System) -> AppAction {
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Up => self.scroll = self.scroll.saturating_sub(1),
                Key::Down => self.scroll = (self.scroll + 1).min(self.max_scroll()),
                Key::Esc => return AppAction::Exit,
                _ => return AppAction::None,
            },
            Event::Touch { y, phase, .. } => match (phase, self.drag) {
                (TouchPhase::Down, _) => {
                    self.drag = Some(y);
                    return AppAction::None;
                }
                (TouchPhase::Move, Some(ly)) => {
                    let rows = (ly as i32 - y as i32) / LINE;
                    if rows == 0 {
                        return AppAction::None;
                    }
                    self.scroll = (self.scroll as i32 + rows).clamp(0, self.max_scroll() as i32) as usize;
                    self.drag = Some((ly as i32 - rows * LINE) as u16);
                }
                _ => {
                    self.drag = None;
                    return AppAction::None;
                }
            },
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn softkey(&mut self, index: usize, _: &mut System) -> AppAction {
        if index == 5 {
            AppAction::Exit
        } else {
            AppAction::None
        }
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let top = CONTENT.top_left.y + 6;
        icons::draw(fb, icons::LOGO, Point::new(10, top + 3), t.ink, t.accent);
        text(fb, "Pr1sme", Point::new(28, top), MonoTextStyle::new(BODY, t.ink));
        for (k, l) in (self.scroll..self.lines.len()).map(|i| self.line(i, sys)).take(Self::rows()).enumerate() {
            let st = MonoTextStyle::new(LABEL, if l.starts_with(' ') { t.muted } else { t.ink });
            text(fb, l, Point::new(10, top + 22 + k as i32 * LINE), st);
        }
    }
}
