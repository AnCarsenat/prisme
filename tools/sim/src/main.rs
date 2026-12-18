//! `prisme-sim`: run Pr1sme payload code on the desktop (ADR-0010, tier 1).
//!
//! The G2 panel (320×240) in a window scaled 3×. PC keys map to G2 keys (see `keymap`), the
//! left mouse button is the finger. Suspend shows a dim "sleeping" frame until any key.
//!
//! `cargo run -p prisme-sim` (options: `-- --dark`, `-- --scale 1|2|4`).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use minifb::{Key as Pc, KeyRepeat, MouseButton, MouseMode, Scale, Window, WindowOptions};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, Platform, TouchPhase, HEIGHT, WIDTH};

/// PC key → the G2 keys to tap. Letters are typed the G2 way: Alpha + the key with that letter
/// (lowercase: Shift, Alpha, key). Ctrl+letter gives the function keys. Keyboard-first apps should
/// be fully usable from this map; see README.md.
fn translate(k: Pc, shift: bool, ctrl: bool) -> Vec<Key> {
    let one = |key| vec![key];
    if ctrl {
        return match k {
            Pc::S => one(Key::Sin),
            Pc::C => one(Key::Cos),
            Pc::T => one(Key::Tan),
            Pc::L => one(Key::Ln),
            Pc::G => one(Key::Log),
            Pc::P => one(Key::Pow),
            Pc::Q => one(Key::Square),
            Pc::N => one(Key::Neg),
            Pc::E => one(Key::Eex),
            Pc::X => one(Key::Xttn),
            Pc::A => one(Key::AbC),
            _ => vec![],
        };
    }
    if let Some(c) = letter(k) {
        let key = Key::for_alpha(c).expect("every letter is on a G2 key");
        return if shift { vec![Key::Alpha, key] } else { vec![Key::Shift, Key::Alpha, key] };
    }
    if shift {
        // Shifted PC symbols that have their own G2 key.
        return match k {
            Pc::Key9 | Pc::Key0 => one(Key::Paren),
            Pc::Key6 => one(Key::Pow),
            Pc::Key8 => one(Key::Multiply),
            Pc::Equal => one(Key::Plus),
            Pc::Comma => vec![Key::Shift, Key::D4],
            Pc::Period => vec![Key::Shift, Key::D5],
            Pc::Tab => one(Key::Shift),
            _ => vec![],
        };
    }
    one(match k {
        Pc::Up => Key::Up,
        Pc::Down => Key::Down,
        Pc::Left => Key::Left,
        Pc::Right => Key::Right,
        Pc::Enter | Pc::NumPadEnter => Key::Enter,
        Pc::Escape => Key::Esc,
        Pc::Backspace | Pc::Delete => Key::Backspace,
        Pc::Home => Key::Home,
        Pc::Tab => Key::Shift,
        Pc::LeftAlt | Pc::RightAlt => Key::Alpha,
        Pc::F1 => Key::Help,
        Pc::F2 => Key::Apps,
        Pc::F3 => Key::Symb,
        Pc::F4 => Key::Plot,
        Pc::F5 => Key::Num,
        Pc::F6 => Key::View,
        Pc::F7 => Key::Cas,
        Pc::F8 => Key::Menu,
        Pc::F9 => Key::Vars,
        Pc::F10 => Key::Toolbox,
        Pc::F11 => Key::Template,
        Pc::F12 | Pc::Pause => Key::On,
        Pc::Key0 | Pc::NumPad0 => Key::D0,
        Pc::Key1 | Pc::NumPad1 => Key::D1,
        Pc::Key2 | Pc::NumPad2 => Key::D2,
        Pc::Key3 | Pc::NumPad3 => Key::D3,
        Pc::Key4 | Pc::NumPad4 => Key::D4,
        Pc::Key5 | Pc::NumPad5 => Key::D5,
        Pc::Key6 | Pc::NumPad6 => Key::D6,
        Pc::Key7 | Pc::NumPad7 => Key::D7,
        Pc::Key8 | Pc::NumPad8 => Key::D8,
        Pc::Key9 | Pc::NumPad9 => Key::D9,
        Pc::Period | Pc::NumPadDot => Key::Dot,
        Pc::Comma => Key::Comma,
        Pc::Equal => return vec![Key::Shift, Key::Dot],
        Pc::Space => Key::Space,
        Pc::NumPadPlus => Key::Plus,
        Pc::Minus | Pc::NumPadMinus => Key::Minus,
        Pc::NumPadAsterisk => Key::Multiply,
        Pc::Slash | Pc::NumPadSlash => Key::Divide,
        Pc::LeftBracket | Pc::RightBracket => Key::Paren,
        _ => return vec![],
    })
}

fn letter(k: Pc) -> Option<char> {
    let letters = [
        Pc::A,
        Pc::B,
        Pc::C,
        Pc::D,
        Pc::E,
        Pc::F,
        Pc::G,
        Pc::H,
        Pc::I,
        Pc::J,
        Pc::K,
        Pc::L,
        Pc::M,
        Pc::N,
        Pc::O,
        Pc::P,
        Pc::Q,
        Pc::R,
        Pc::S,
        Pc::T,
        Pc::U,
        Pc::V,
        Pc::W,
        Pc::X,
        Pc::Y,
        Pc::Z,
    ];
    letters.iter().position(|&l| l == k).map(|i| (b'A' + i as u8) as char)
}

struct Sim {
    window: Window,
    fb: Framebuffer,
    frame: Vec<u32>,
    queue: VecDeque<Event>,
    finger_down: bool,
    backlight: u8,
}

impl Sim {
    fn new(scale: Scale) -> Self {
        let mut window = Window::new(
            "Pr1sme simulator (HP Prime G2) — F1 Help, F2 Apps, F12 On",
            WIDTH as usize,
            HEIGHT as usize,
            WindowOptions { scale, ..WindowOptions::default() },
        )
        .unwrap_or_else(|e| {
            eprintln!("cannot open a window: {e}");
            std::process::exit(1)
        });
        window.set_target_fps(60);
        Self {
            window,
            fb: Framebuffer::new(),
            frame: vec![0; (WIDTH * HEIGHT) as usize],
            queue: VecDeque::new(),
            finger_down: false,
            backlight: 255,
        }
    }

    /// Pump the window once and turn PC input into G2 events.
    fn pump(&mut self) {
        self.window.update_with_buffer(&self.frame, WIDTH as usize, HEIGHT as usize).ok();
        let shift = self.window.is_key_down(Pc::LeftShift) || self.window.is_key_down(Pc::RightShift);
        let ctrl = self.window.is_key_down(Pc::LeftCtrl) || self.window.is_key_down(Pc::RightCtrl);
        for k in self.window.get_keys_pressed(KeyRepeat::Yes) {
            for key in translate(k, shift, ctrl) {
                self.queue.push_back(Event::Key { key, pressed: true });
                self.queue.push_back(Event::Key { key, pressed: false });
            }
        }
        let down = self.window.get_mouse_down(MouseButton::Left);
        if let Some((x, y)) = self.window.get_mouse_pos(MouseMode::Clamp) {
            let (x, y) = (x as u16, y as u16);
            let phase = match (self.finger_down, down) {
                (false, true) => Some(TouchPhase::Down),
                (true, true) => Some(TouchPhase::Move),
                (true, false) => Some(TouchPhase::Up),
                (false, false) => None,
            };
            if let Some(phase) = phase {
                self.queue.push_back(Event::Touch { x, y, phase });
            }
        }
        self.finger_down = down;
        // Mouse wheel = pinch around the pointer.
        if let (Some((_, dy)), Some((x, y))) =
            (self.window.get_scroll_wheel(), self.window.get_mouse_pos(MouseMode::Clamp))
        {
            if dy != 0.0 {
                let scale_milli = if dy > 0.0 { 1250 } else { 800 };
                self.queue.push_back(Event::Pinch { x: x as u16, y: y as u16, scale_milli });
            }
        }
    }

    fn blit(&mut self) {
        let dim = |c: u8| (c as u32 * (self.backlight as u32 + 30).min(255) / 255) as u8;
        for (dst, [r, g, b]) in self.frame.iter_mut().zip(self.fb.to_rgb888()) {
            *dst = (dim(r) as u32) << 16 | (dim(g) as u32) << 8 | dim(b) as u32;
        }
    }
}

impl Platform for Sim {
    fn framebuffer(&mut self) -> &mut Framebuffer {
        &mut self.fb
    }

    fn present(&mut self) {
        self.blit();
    }

    fn next_event(&mut self, timeout_ms: Option<u32>) -> Option<Event> {
        let deadline = timeout_ms.map(|t| Instant::now() + Duration::from_millis(t as u64));
        loop {
            if let Some(ev) = self.queue.pop_front() {
                return Some(ev);
            }
            if !self.window.is_open() || deadline.is_some_and(|d| Instant::now() >= d) {
                return None;
            }
            self.pump();
        }
    }

    fn set_backlight(&mut self, level: u8) {
        self.backlight = level;
        self.blit();
    }

    fn suspend(&mut self) {
        // Show a dark panel until any key, like waking a sleeping calculator.
        self.frame.fill(0);
        self.queue.clear();
        while self.window.is_open() {
            self.window.update_with_buffer(&self.frame, WIDTH as usize, HEIGHT as usize).ok();
            if !self.window.get_keys_pressed(KeyRepeat::No).is_empty() || self.window.get_mouse_down(MouseButton::Left)
            {
                break;
            }
        }
        // Drop the wake-up key so it doesn't also act.
        self.window.update();
        self.queue.clear();
    }

    fn battery(&self) -> Option<Battery> {
        Some(Battery { percent: 87, charging: false })
    }

    fn clock(&self) -> Option<Clock> {
        let now = jiff::Zoned::now();
        Some(Clock {
            year: now.year() as u16,
            month: now.month() as u8,
            day: now.day() as u8,
            hour: now.hour() as u8,
            minute: now.minute() as u8,
        })
    }

    fn is_open(&self) -> bool {
        self.window.is_open()
    }
}

fn main() {
    let mut scale = Scale::X2;
    let mut theme = prisme_launcher::LIGHT;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dark" => theme = prisme_launcher::DARK,
            "--scale" => match args.next().as_deref() {
                Some("1") => scale = Scale::X1,
                Some("2") => scale = Scale::X2,
                Some("4") => scale = Scale::X4,
                _ => usage(),
            },
            _ => usage(),
        }
    }
    let mut sim = Sim::new(scale);
    prisme_launcher::run(&mut sim, theme);
}

fn usage() -> ! {
    eprintln!("usage: prisme-sim [--dark] [--scale 1|2|4]");
    std::process::exit(2)
}
