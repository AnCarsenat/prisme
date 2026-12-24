//! **prisme-sdk**: everything a Pr1sme app needs, in one import.
//!
//! ```ignore
//! use prisme_sdk::prelude::*;
//! ```
//!
//! An app is a type that implements [`App`](prisme_ui::App): a name, six soft keys, `handle` for
//! keys and touches, `softkey` for taps on the soft keys, and `draw`. The launcher draws the top
//! bar, the help line and the soft keys around it, and keeps the global keys (On, Apps, Home,
//! CAS). This crate adds the small pieces that every app otherwise writes again:
//!
//! - [`Screen`]: drawing with the theme's colours and the project's font (clear, text, a title
//!   line, list rows, a message line), light and dark alike;
//! - [`List`]: a numbered list that scrolls, picked with ↑↓ Enter, a digit, or a tap;
//! - [`pressed`], [`tapped`], [`eval`]: read an event, work a number out like Calc does;
//! - [`render`]: the app on screen as the launcher shows it;
//! - [`Every`], [`elapsed`]: timers on the steady clock (`sys.millis`), with
//!   [`App::next_tick`](prisme_ui::App::next_tick) to be woken in time;
//! - [`testing::Harness`] (feature `std`): drive an app with keys and taps in a test and compare
//!   frames with golden PNG files, without the launcher; its clock moves only when the test says
//!   (`advance`, `run_for`).
//!
//! The crates under it are re-exported whole ([`ui`], [`hal`], [`math`], [`cas`], [`fs`]) for
//! what the prelude leaves out. See `docs/SDK.md` for a walk-through and `templates/app` for a
//! complete app.
//!
//! `no_std` + `alloc`, like the rest: the same app runs on the calculator, the simulator and in
//! tests.

#![no_std]

extern crate alloc;
#[cfg(any(feature = "std", test))]
extern crate std;

mod list;
mod screen;
#[cfg(any(feature = "std", test))]
pub mod testing;
mod timer;

pub use embedded_graphics;
pub use prisme_cas as cas;
pub use prisme_fs as fs;
pub use prisme_hal as hal;
pub use prisme_math as math;
pub use prisme_ui as ui;

pub use list::{List, ListAction};
pub use screen::{Screen, BOTTOM, LEFT, RIGHT, TOP};
pub use timer::{elapsed, Every};

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use prisme_hal::{Event, Framebuffer, Key, TouchPhase, HEIGHT, WIDTH};
use prisme_ui::{App, System};

/// Everything an app usually needs: `use prisme_sdk::prelude::*;`.
pub mod prelude {
    pub use alloc::boxed::Box;
    pub use alloc::format;
    pub use alloc::string::{String, ToString};
    pub use alloc::vec;
    pub use alloc::vec::Vec;

    pub use embedded_graphics::mono_font::MonoTextStyle;
    pub use embedded_graphics::pixelcolor::Rgb565;
    pub use embedded_graphics::prelude::*;
    pub use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

    pub use prisme_cas::Cas;
    pub use prisme_fs::SharedFs;
    pub use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase, HEIGHT, WIDTH};
    pub use prisme_ui::font::{self, BODY, CODE, LABEL, LROW, ROW};
    pub use prisme_ui::form::{Field, Form, FormAction, Value};
    pub use prisme_ui::input::{draw_line, Input, TextInput};
    pub use prisme_ui::picker::{Picked, Picker};
    pub use prisme_ui::{
        fill_rect, text, text_width, Angle, App, AppAction, System, Theme, CONTENT, DARK, HELP_H, LIGHT,
    };

    pub use crate::{
        elapsed, eval, pressed, render, tapped, Every, List, ListAction, Screen, BOTTOM, LEFT, RIGHT, TOP,
    };
}

/// The key of a key press (`None` for releases, touches and pinches).
pub fn pressed(ev: &Event) -> Option<Key> {
    match *ev {
        Event::Key { key, pressed: true } => Some(key),
        _ => None,
    }
}

/// Where a finger was lifted: a tap (`None` for anything else). Panel pixels.
pub fn tapped(ev: &Event) -> Option<Point> {
    match *ev {
        Event::Touch { x, y, phase: TouchPhase::Up } => Some(Point::new(x as i32, y as i32)),
        _ => None,
    }
}

/// Work out a number as Calc does: `2*pi`, `sqrt(2)/2`, `A+1` with the Home variables, and
/// trigonometry in the angle mode of the top bar.
pub fn eval(sys: &System, src: &str) -> Result<f64, prisme_math::Error> {
    let ctx = prisme_math::Ctx { degrees: sys.angle == prisme_ui::Angle::Deg, vars: sys.vars, ..Default::default() };
    prisme_math::eval(src, &ctx)
}

/// Draw `app` as the launcher shows it: its content, then the top bar with its title, its help
/// line and its soft keys. For tests and screenshots; the launcher does the same itself.
pub fn render(app: &dyn App, sys: &System, fb: &mut Framebuffer) {
    app.draw(fb, sys);
    prisme_ui::topbar::draw(fb, sys, &app.title(sys));
    if app.softkeys_shown() {
        if let Some(help) = app.help(sys) {
            let t = sys.theme;
            let y = HEIGHT as i32 - prisme_ui::SOFT_H - prisme_ui::HELP_H;
            let strip = Rectangle::new(Point::new(0, y), Size::new(WIDTH, prisme_ui::HELP_H as u32));
            prisme_ui::fill_rect(fb, strip, t.paper);
            prisme_ui::text(fb, &help, Point::new(4, y), MonoTextStyle::new(prisme_ui::font::LABEL, t.muted));
        }
        prisme_ui::softkeys::draw(fb, &sys.theme, &app.softkeys(sys), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_uses_the_angle_and_the_home_variables() {
        let mut sys = System::default();
        sys.vars[0] = Some(4.0);
        assert_eq!(eval(&sys, "A*2+1"), Ok(9.0));
        sys.angle = prisme_ui::Angle::Deg;
        let s = eval(&sys, "sin(30)").unwrap();
        assert!((s - 0.5).abs() < 1e-12);
        assert!(eval(&sys, "1+").is_err());
    }

    #[test]
    fn events_read_simply() {
        assert_eq!(pressed(&Event::Key { key: Key::Enter, pressed: true }), Some(Key::Enter));
        assert_eq!(pressed(&Event::Key { key: Key::Enter, pressed: false }), None);
        assert_eq!(tapped(&Event::Touch { x: 3, y: 4, phase: TouchPhase::Up }), Some(Point::new(3, 4)));
        assert_eq!(tapped(&Event::Touch { x: 3, y: 4, phase: TouchPhase::Down }), None);
    }
}
