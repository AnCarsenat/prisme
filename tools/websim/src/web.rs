//! The JavaScript side of [`crate::core::Core`]: values in and out, nothing else.

use prisme_hal::{Clock, Event, Key, TouchPhase, HEIGHT, WIDTH};
use wasm_bindgen::prelude::*;

use crate::core::Core;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn error(s: &str);
}

/// A panic (a bug) goes to the browser's console before the module stops.
#[cfg(target_arch = "wasm32")]
fn report_panics() {
    std::panic::set_hook(Box::new(|info| error(&format!("Pr1sme simulator: {info}"))));
}

#[cfg(not(target_arch = "wasm32"))]
fn report_panics() {}

/// A touch phase from the page: 0 down, 1 move, 2 up.
pub fn phase(p: u8) -> Option<TouchPhase> {
    Some(match p {
        0 => TouchPhase::Down,
        1 => TouchPhase::Move,
        2 => TouchPhase::Up,
        _ => return None,
    })
}

/// A point of the canvas (CSS pixels from its top left, its shown size) in panel pixels.
pub fn panel_point(x: f64, y: f64, shown_w: f64, shown_h: f64) -> (u16, u16) {
    let px = if shown_w > 0.0 { x * WIDTH as f64 / shown_w } else { 0.0 };
    let py = if shown_h > 0.0 { y * HEIGHT as f64 / shown_h } else { 0.0 };
    (px.clamp(0.0, (WIDTH - 1) as f64) as u16, py.clamp(0.0, (HEIGHT - 1) as f64) as u16)
}

/// The on-screen keypad (see [`crate::keypad::layout`]).
#[wasm_bindgen]
pub fn keypad() -> String {
    crate::keypad::layout()
}

#[wasm_bindgen]
pub struct Simulator {
    core: Core,
}

#[wasm_bindgen]
impl Simulator {
    /// `saved`: the files the page kept ([`Simulator::save_files`]), if any.
    #[wasm_bindgen(constructor)]
    pub fn new(dark: bool, saved: Option<String>) -> Simulator {
        report_panics();
        Simulator { core: Core::new(dark, saved.as_deref()) }
    }

    /// Run what is waiting. `now_ms`: a steady clock (`performance.now()`); the rest: the local
    /// time. Returns the milliseconds to wait before the next step, or -1: until the next
    /// input.
    pub fn step(&mut self, now_ms: f64, year: u16, month: u8, day: u8, hour: u8, minute: u8) -> i32 {
        let clock = Clock { year, month, day, hour, minute };
        match self.core.step(now_ms.max(0.0) as u64, Some(clock)) {
            Some(ms) => ms.min(i32::MAX as u32) as i32,
            None => -1,
        }
    }

    /// A PC key (`KeyboardEvent.key`). False: not a G2 key, the browser may have it.
    pub fn key(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        self.core.pc_key(key, ctrl, shift)
    }

    /// A keypad key held down, by HP's key code (Shift and Alpha: they hold for every key
    /// pressed until [`Simulator::release`]).
    pub fn press(&mut self, code: u8) {
        if let Some(k) = Key::from_code(code) {
            self.core.key(k, true);
        }
    }

    /// A keypad key let go ([`Simulator::press`]).
    pub fn release(&mut self, code: u8) {
        if let Some(k) = Key::from_code(code) {
            self.core.key(k, false);
        }
    }

    /// A keypad key, by HP's key code: pressed and released.
    pub fn tap(&mut self, code: u8) {
        if let Some(k) = Key::from_code(code) {
            self.core.tap(k);
        }
    }

    /// A finger on the canvas: CSS pixels from its top left, the canvas's shown size, phase 0
    /// down, 1 move, 2 up.
    pub fn touch(&mut self, x: f64, y: f64, shown_w: f64, shown_h: f64, phase_code: u8) {
        let Some(phase) = phase(phase_code) else { return };
        let (x, y) = panel_point(x, y, shown_w, shown_h);
        self.core.push(Event::Touch { x, y, phase });
    }

    /// A pinch step around a point (as [`Simulator::touch`]): `scale` is the change in finger
    /// distance (1 none, above 1 apart); `spread_*` the fingers' distance now, `change_*` its
    /// growth since the last step, in CSS pixels (all 0 for the mouse wheel).
    #[allow(clippy::too_many_arguments)]
    pub fn pinch(
        &mut self,
        x: f64,
        y: f64,
        shown_w: f64,
        shown_h: f64,
        scale: f64,
        spread_x: f64,
        spread_y: f64,
        change_x: f64,
        change_y: f64,
    ) {
        let (px, py) = panel_point(x, y, shown_w, shown_h);
        let sx = if shown_w > 0.0 { WIDTH as f64 / shown_w } else { 0.0 };
        let sy = if shown_h > 0.0 { HEIGHT as f64 / shown_h } else { 0.0 };
        let scale_milli = (scale * 1000.0).clamp(1.0, u16::MAX as f64) as u16;
        let spread =
            ((spread_x * sx).clamp(0.0, u16::MAX as f64) as u16, (spread_y * sy).clamp(0.0, u16::MAX as f64) as u16);
        let change = (
            (change_x * sx).clamp(i16::MIN as f64, i16::MAX as f64) as i16,
            (change_y * sy).clamp(i16::MIN as f64, i16::MAX as f64) as i16,
        );
        self.core.push(Event::Pinch { x: px, y: py, scale_milli, spread, change });
    }

    /// The new frame (320×240 RGBA), or nothing if the screen did not change.
    pub fn take_frame(&mut self) -> Option<Vec<u8>> {
        self.core.take_frame().map(<[u8]>::to_vec)
    }

    /// Off or screen off: show a dark panel; any key or touch wakes it.
    pub fn asleep(&self) -> bool {
        self.core.asleep()
    }

    /// Why the simulator stopped (Restart to HP OS, USB loading mode), if it did.
    pub fn stopped(&self) -> Option<String> {
        self.core.stopped().map(str::to_string)
    }

    /// Pr1sme again after a stop, on the same files.
    pub fn restart(&mut self) {
        self.core.restart();
    }

    /// Did the files change since the last call?
    pub fn files_changed(&mut self) -> bool {
        self.core.files_changed()
    }

    /// The files as text, to keep for the next visit.
    pub fn save_files(&self) -> String {
        self.core.save_files()
    }

    /// Log lines since the last call, one a line.
    pub fn take_log(&mut self) -> String {
        self.core.take_log().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_points() {
        assert_eq!(panel_point(0.0, 0.0, 640.0, 480.0), (0, 0));
        assert_eq!(panel_point(320.0, 240.0, 640.0, 480.0), (160, 120));
        assert_eq!(panel_point(959.0, 719.0, 960.0, 720.0), (319, 239));
        assert_eq!(panel_point(2000.0, -5.0, 640.0, 480.0), (319, 0), "clamped to the panel");
        assert_eq!(panel_point(10.0, 10.0, 0.0, 0.0), (0, 0), "no size yet");
    }

    #[test]
    fn phases() {
        assert_eq!(phase(0), Some(TouchPhase::Down));
        assert_eq!(phase(1), Some(TouchPhase::Move));
        assert_eq!(phase(2), Some(TouchPhase::Up));
        assert_eq!(phase(3), None);
    }

    #[test]
    fn the_page_api_on_the_host() {
        let mut s = Simulator::new(false, None);
        assert!(s.step(0.0, 2027, 1, 1, 9, 30) > 0);
        assert_eq!(s.take_frame().map(|f| f.len()), Some((WIDTH * HEIGHT * 4) as usize));
        s.tap(Key::D1.code());
        s.tap(200); // not a key: ignored
        s.touch(10.0, 10.0, 640.0, 480.0, 0);
        s.touch(10.0, 10.0, 640.0, 480.0, 2);
        s.pinch(320.0, 240.0, 640.0, 480.0, 1.25, 0.0, 0.0, 0.0, 0.0);
        assert!(s.step(20.0, 2027, 1, 1, 9, 30) >= 0);
        assert!(!s.asleep());
        assert_eq!(s.stopped(), None);
        assert!(s.save_files().starts_with("PR1SME-FS 1\n"));
    }
}
