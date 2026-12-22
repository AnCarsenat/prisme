//! What a script running in the Python app sees of the calculator: a screen to draw on, the
//! keys, the touch screen. The `prisme` module sends its requests here (see driver.py); the
//! rest go to the [`Services`](crate::Services).

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565, Rgb888};
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase, HEIGHT, WIDTH};
use prisme_ui::BAR_H;

/// The drawing area: the whole screen below the top bar, which stays (the exam badge with it).
pub const W: i32 = WIDTH as i32;
pub const H: i32 = HEIGHT as i32 - BAR_H;
/// Key presses kept until the script reads them.
const QUEUE: usize = 32;

/// How the screen answers a request.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Now(Result<String, String>),
    /// Answer when a key comes ([`Screen::key_for_waiting`]).
    WaitKey,
    /// Answer with a typed line; the argument is the prompt.
    Input(String),
    /// Answer when the user has answered this menu, form or message.
    Dialog(Box<crate::dialog::Dialog>),
    /// Not a screen request.
    NotMine,
}

pub struct Screen {
    /// Drawn below the top bar: row y of the script is row y + BAR_H here.
    fb: Box<Framebuffer>,
    drawn: bool,
    keys: VecDeque<Key>,
    down: Vec<Key>,
    touch: Option<(i32, i32)>,
}

impl Default for Screen {
    fn default() -> Self {
        Self::new()
    }
}

/// The name a script gives a key: "up", "enter", "7", "plus".
pub fn key_name(k: Key) -> String {
    let n = format!("{k:?}");
    match n.strip_prefix('D') {
        Some(d) if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => d.into(),
        _ => n.to_ascii_lowercase(),
    }
}

fn key_named(name: &str) -> Option<Key> {
    Key::ALL.iter().copied().find(|k| key_name(*k) == name)
}

fn color(s: &str) -> Rgb565 {
    let v = s.parse::<u32>().unwrap_or(0);
    Rgb888::new((v >> 16) as u8, (v >> 8) as u8, v as u8).into()
}

impl Screen {
    pub fn new() -> Self {
        let mut fb = Box::new(Framebuffer::new());
        let _ = fb.clear(Rgb565::WHITE);
        Screen { fb, drawn: false, keys: VecDeque::new(), down: Vec::new(), touch: None }
    }

    /// The script has drawn something: show the drawing rather than the console.
    pub fn drawn(&self) -> bool {
        self.drawn
    }

    /// A key or touch, for the script.
    pub fn event(&mut self, ev: &Event) {
        match *ev {
            Event::Key { key, pressed: true } => {
                if !self.down.contains(&key) {
                    self.down.push(key);
                }
                if self.keys.len() < QUEUE {
                    self.keys.push_back(key);
                }
            }
            Event::Key { key, pressed: false } => self.down.retain(|k| *k != key),
            Event::Touch { x, y, phase } => {
                self.touch = (phase != TouchPhase::Up).then_some((x as i32, y as i32 - BAR_H));
            }
            _ => {}
        }
    }

    /// The next key pressed, for a script waiting for one.
    pub fn key_for_waiting(&mut self) -> Option<Result<String, String>> {
        self.keys.pop_front().map(|k| Ok(key_name(k)))
    }

    pub fn call(&mut self, verb: &str, arg: &str) -> Answer {
        Answer::Now(Ok(match verb {
            "show" => {
                self.draw_ops(arg);
                String::new()
            }
            "key" => self.keys.pop_front().map(key_name).unwrap_or_default(),
            "wait_key" => match self.key_for_waiting() {
                Some(a) => return Answer::Now(a),
                None => return Answer::WaitKey,
            },
            "is_down" => match key_named(arg) {
                Some(k) => if self.down.contains(&k) { "1" } else { "" }.into(),
                None => return Answer::Now(Err(format!("no key called {arg:?}"))),
            },
            "touch" => self.touch.map(|(x, y)| format!("{x} {y}")).unwrap_or_default(),
            "input" => return Answer::Input(arg.into()),
            v if crate::dialog::VERBS.contains(&v) => {
                return match crate::dialog::Dialog::open(v, arg) {
                    Ok(d) => Answer::Dialog(Box::new(d)),
                    Err(e) => Answer::Now(Err(e)),
                }
            }
            _ => return Answer::NotMine,
        }))
    }

    /// Ops separated by ';': C colour, P x y colour, L x0 y0 x1 y1 colour,
    /// R x y w h colour fill, O x y r colour fill, T x y colour text (text last, % escaped).
    fn draw_ops(&mut self, ops: &str) {
        self.drawn = true;
        let fb = &mut *self.fb;
        let at = |x: i32, y: i32| Point::new(x, y + BAR_H);
        for op in ops.split(';') {
            let f: Vec<&str> = op.splitn(6, ' ').collect();
            let n = |i: usize| f.get(i).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            let c = |i: usize| color(f.get(i).copied().unwrap_or("0"));
            let style = |i: usize, fill: bool| {
                if fill {
                    PrimitiveStyle::with_fill(c(i))
                } else {
                    PrimitiveStyle::with_stroke(c(i), 1)
                }
            };
            let mut clip = fb.clipped(&Rectangle::new(Point::new(0, BAR_H), Size::new(W as u32, H as u32)));
            let _ = match f[0] {
                "C" => clip.clear(c(1)),
                "P" => Pixel(at(n(1), n(2)), c(3)).draw(&mut clip),
                "L" => Line::new(at(n(1), n(2)), at(n(3), n(4))).into_styled(style(5, false)).draw(&mut clip),
                "R" if n(3) > 0 && n(4) > 0 => Rectangle::new(at(n(1), n(2)), Size::new(n(3) as u32, n(4) as u32))
                    .into_styled(style(5, n(6) == 1))
                    .draw(&mut clip),
                "O" if n(3) >= 0 => {
                    let fill = f.get(5) == Some(&"1");
                    Circle::with_center(at(n(1), n(2)), 2 * n(3) as u32 + 1).into_styled(style(4, fill)).draw(&mut clip)
                }
                "T" => {
                    // The text is the rest of the line, spaces and all. Text going above the
                    // drawing lands in rows that are never shown.
                    let p: Vec<&str> = op.splitn(5, ' ').collect();
                    if let [_, x, y, c, s] = p[..] {
                        let s = s.replace("%3B", ";").replace("%0A", " ").replace("%25", "%");
                        let (x, y) = (x.parse().unwrap_or(0), y.parse().unwrap_or(0));
                        prisme_ui::text(fb, &s, at(x, y), MonoTextStyle::new(prisme_ui::font::BODY, color(c)));
                    }
                    Ok(())
                }
                _ => Ok(()),
            };
        }
    }

    /// Put the drawing on the screen, below the top bar.
    pub fn draw(&self, fb: &mut Framebuffer) {
        let area = Rectangle::new(Point::new(0, BAR_H), Size::new(W as u32, H as u32));
        let start = (BAR_H as u32 * WIDTH) as usize;
        let px = self.fb.pixels()[start..].iter().map(|p| Rgb565::from(RawU16::new(*p)));
        let _ = fb.fill_contiguous(&area, px);
    }
}
