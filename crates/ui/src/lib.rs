//! Pr1sme UI kit, shared by the launcher and every app.
//!
//! Screen layout, like the HP Prime: a thin **top bar** (logo, time, date, angle and CAS modes,
//! battery — the modes are tappable), the app's content, and a **soft-key menu** of six touch
//! buttons along the bottom. A **status panel** (tap the time/battery, or Shift+Home) shows the
//! full date, time and battery and toggles angle, CAS mode and theme.
//!
//! `no_std` + `alloc`: runs on the device, the simulator and in tests.

#![no_std]

extern crate alloc;

pub mod brackets;
pub mod build;
pub mod catalog;
pub mod clipboard;
pub mod complete;
pub mod data;
pub mod drag;
pub mod font;
pub mod form;
pub mod held;
pub mod icons;
pub mod input;
pub mod mathinput;
pub mod menu;
pub mod panel;
pub mod picker;
pub mod power;
mod prisme_sans;
pub mod procs;
pub mod pycomplete;
pub mod pysyntax;
pub mod request;
pub mod softkeys;
pub mod system;
pub mod textbook;
pub mod theme;
pub mod toolbox;
pub mod topbar;
pub mod zoom;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, HEIGHT, WIDTH};

pub use system::{Angle, CasMode, Entry, System};
pub use theme::{Theme, DARK, LIGHT};

/// Panel width as `i32`, for drawing arithmetic.
pub const WIDTH_I: i32 = WIDTH as i32;

/// Top bar height.
pub const BAR_H: i32 = 14;
/// Soft-key menu height.
pub const SOFT_H: i32 = 15;

/// Height of the help line drawn above the soft keys (see `App::help`).
pub const HELP_H: i32 = font::LROW + 2;
/// The area an app with a soft-key menu draws in.
pub const CONTENT: Rectangle =
    Rectangle::new(Point::new(0, BAR_H), Size::new(WIDTH, HEIGHT - BAR_H as u32 - SOFT_H as u32));

/// What an app asks its host to do after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppAction {
    None,
    Redraw,
    /// Leave the app, back to the home screen.
    Exit,
    /// Open the Toolbox over the app (a soft key standing in for the Toolbox key).
    Toolbox,
    /// Close Pr1sme and start it again, the calculator staying on (Settings > System > Restart
    /// Pr1sme, after the user confirmed). Refused during exam mode, like
    /// [`AppAction::RestartToHpOs`]: on the device `pr1sme` syncs the files and exits with its
    /// own code, and the session script starts it again at once (no reboot).
    RestartPr1sme,
    /// Close Pr1sme and restart the calculator into HP OS (Settings > System, after the user
    /// confirmed). The host refuses it during exam mode. On the device the launcher returns,
    /// `pr1sme` syncs the files and exits with its restart code, and the session script
    /// reboots (`payloads/linux-calc/README.md`); nothing on the host machine reboots.
    RestartToHpOs,
    /// Close Pr1sme and restart the chip into the boot ROM's USB loading mode (Serial
    /// Download, USB `15a2:0080`), so the next RAM boot needs no short on BOOT_MODE1 (Settings,
    /// System page, after the user confirmed). Refused during exam mode, like
    /// [`AppAction::RestartToHpOs`]; the same path: `pr1sme` exits with its own code and the
    /// session script runs `reboot -s`.
    RestartToUsbLoading,
    /// Turn the calculator off for real (Settings > System > Power off): the host asks first
    /// (`prisme_launcher::off_question`: what a real power-off loses), then powers off. Allowed
    /// during an exam, as on HP OS: the power-off ends Pr1sme and the exam with it.
    PowerOff,
    /// The app has a [`request::Request`] for another app (Calc's `graph(x^2)`): the host takes
    /// it with [`App::take_request`], gives it to that app ([`App::receive`]), tells this one
    /// what came of it ([`App::answered`]) and, when it was accepted, switches to that app.
    Request,
}

/// A full-screen app hosted by the launcher. The host draws the top bar and the soft-key menu and
/// handles the global keys (On, Apps, Shift+Home); the app draws [`CONTENT`] and gets the rest.
pub trait App {
    /// Shown in the status panel and window titles.
    fn name(&self) -> &str;

    /// The six soft-key labels ("" for an empty slot).
    fn softkeys(&self, sys: &System) -> [&str; 6];

    /// A key or touch inside the content area.
    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction;

    /// Soft key `index` (0..6) was tapped.
    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction;

    /// Draw the content area.
    fn draw(&self, fb: &mut Framebuffer, sys: &System);

    /// The screen's name in the top bar, as HP OS names its screens ("Graph Symbolic View").
    fn title(&self, _sys: &System) -> alloc::string::String {
        self.name().into()
    }

    /// The help line above the soft keys, as on HP OS ("Enter function"); drawn by the host.
    fn help(&self, _sys: &System) -> Option<alloc::string::String> {
        None
    }

    /// False to hide the soft keys (a full-screen plot); the app then gets every touch.
    fn softkeys_shown(&self) -> bool {
        true
    }

    /// Shift+Esc (Clear): wipe the history or the form. Returns false if there is nothing to clear.
    fn clear(&mut self, _sys: &mut System) -> bool {
        false
    }

    /// Insert text chosen in the Toolbox (`sin()`, `pi`...) at the cursor, if the app has a text
    /// entry open. Returns `None` when it has nowhere to put it.
    fn insert(&mut self, _text: &str) -> Option<AppAction> {
        None
    }

    /// Called often while [`App::busy`] (a script running), about once a second otherwise, and
    /// sooner when [`App::next_tick`] asks. It may also come early (after any key): read
    /// [`System::millis`] to know how much time has passed.
    fn tick(&mut self, _sys: &mut System) -> AppAction {
        AppAction::None
    }

    /// In how many milliseconds the app wants its next [`App::tick`] (an animation frame, a
    /// blinking cursor, a timer running out). `None`: no hurry, about once a second. The host
    /// waits no less than [`MIN_TICK_MS`]; see [`tick_wait`].
    fn next_tick(&self, _sys: &System) -> Option<u32> {
        None
    }

    /// Something is running that needs ticks soon (and the On key stops it).
    fn busy(&self) -> bool {
        false
    }

    /// The On key while busy: stop what runs. False: it was not stopped, On turns the screen off as usual.
    fn interrupt(&mut self, _sys: &mut System) -> bool {
        false
    }

    /// Shift+Help (cut), Shift+View (copy) or Shift+Menu (paste), caught by the host: do it on
    /// the text entry the keys go to (or the history item chosen), with [`System::clipboard`]
    /// ([`clipboard`]). False when there is nothing to do it on: no text entry, nothing to cut
    /// or copy, an empty clipboard; Shift+Menu then presses the soft keys from the keyboard.
    /// [`input::TextInput::clip`] and [`mathinput::MathInput::clip`] do it for an entry.
    fn clip(&mut self, _op: clipboard::Clip, _sys: &mut System) -> bool {
        false
    }

    /// The Alpha state of the text entry the keys go to ([`input::modifier_key`]); `Off` when
    /// there is none. With Alpha on, Shift switches the letters' case, so the host does not take
    /// it as the start of Shift+Home, Shift+Menu or Shift+On; and it types a PC keyboard's
    /// characters from this state ([`input::keys_for_char`]) so a lock stays on.
    fn alpha(&self) -> input::Alpha {
        input::Alpha::Off
    }

    /// The Shift state of the text entry the keys go to (with [`App::alpha`]: its modifiers),
    /// `None` when there is none. The host needs both to hold Shift and Alpha down for several
    /// keys ([`held`]); without them a held modifier works as a tap (first key only).
    fn shift(&self) -> Option<bool> {
        None
    }

    /// A global Shift combination (Shift+Home, Shift+Menu...) was used by the host: forget the
    /// Shift the app saw first. By default a second Shift cancels it, as the keyboard would.
    fn cancel_shift(&mut self, sys: &mut System) {
        self.handle(Event::Key { key: prisme_hal::Key::Shift, pressed: true }, sys);
    }

    /// False for an app that must never run during an exam, whatever the exam allows: the real
    /// shell (a root shell reads what an exam hides, ADR-0016). The host drops such an app, and
    /// with it what it runs, the moment exam mode starts.
    fn exam_safe(&self) -> bool {
        true
    }

    /// The app's own Toolbox, when it depends on what the app is doing (Python: the modules
    /// imported). `None`: the usual one.
    fn toolbox(&mut self, _sys: &System) -> Option<toolbox::Toolbox> {
        None
    }

    /// The request the app made when it returned [`AppAction::Request`]; the host takes it.
    fn take_request(&mut self) -> Option<request::Request> {
        None
    }

    /// Another app's request for this one ([`request`]): do it and say what was done, in a few
    /// words for the other app's history ("x^2 added (F3)"), or why not. The host shows this
    /// app next when it is `Ok`. By default an app takes none.
    fn receive(
        &mut self,
        req: &request::Request,
        _sys: &mut System,
    ) -> Result<alloc::string::String, alloc::string::String> {
        Err(alloc::format!("{} takes no requests", req.app()))
    }

    /// What came of the last request this app made: the target's answer, or why it could not
    /// be done (exam mode blocks the app). For the history line of the command.
    fn answered(&mut self, _result: Result<alloc::string::String, alloc::string::String>) {}
}

/// The longest a host waits between two ticks: the top bar's clock stays current.
pub const IDLE_TICK_MS: u32 = 1000;
/// How often a [`App::busy`] app is ticked.
pub const BUSY_TICK_MS: u32 = 15;
/// The shortest wait [`App::next_tick`] can ask for (100 ticks a second at most).
pub const MIN_TICK_MS: u32 = 10;

/// How long a host waits for an event before the next tick: a second when idle, less when the
/// app is busy or asked for an earlier tick (`next`), never under [`MIN_TICK_MS`] for `next`.
pub fn tick_wait(busy: bool, next: Option<u32>) -> u32 {
    let mut wait = IDLE_TICK_MS;
    if busy {
        wait = wait.min(BUSY_TICK_MS);
    }
    if let Some(ms) = next {
        wait = wait.min(ms.max(MIN_TICK_MS));
    }
    wait
}

pub(crate) fn fill(fb: &mut Framebuffer, r: Rectangle, c: Rgb565) {
    let _ = r.into_styled(PrimitiveStyle::with_fill(c)).draw(fb);
}

/// Fill a rectangle with one colour.
pub fn fill_rect(fb: &mut Framebuffer, r: Rectangle, c: Rgb565) {
    fill(fb, r, c);
}

/// Draw `s` with its top-left at `at`; returns the x just after it.
pub fn text(fb: &mut Framebuffer, s: &str, at: Point, st: MonoTextStyle<'_, Rgb565>) -> i32 {
    let color = st.text_color.unwrap_or(Rgb565::BLACK);
    if font::is(st.font, font::SMALL) {
        return font::draw_small(fb, s, at.x, at.y, color);
    }
    if font::is(st.font, font::CODE) {
        return font::draw_mono(fb, s, at.x, at.y, color);
    }
    font::draw(fb, s, at.x, at.y, color)
}

/// Width in pixels of `s` in a monospace style.
pub fn text_width(s: &str, st: MonoTextStyle<'_, Rgb565>) -> i32 {
    if font::is(st.font, font::SMALL) {
        return (font::small_advance(s) - 1).max(0);
    }
    if font::is(st.font, font::CODE) {
        return s.chars().count() as i32 * font::MONO_W;
    }
    font::width(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_wait_is_a_second_when_idle() {
        assert_eq!(tick_wait(false, None), IDLE_TICK_MS);
        assert_eq!(tick_wait(false, Some(5000)), IDLE_TICK_MS, "never longer than a second");
    }

    #[test]
    fn tick_wait_is_short_while_busy() {
        assert_eq!(tick_wait(true, None), BUSY_TICK_MS);
        assert_eq!(tick_wait(true, Some(500)), BUSY_TICK_MS);
        assert_eq!(tick_wait(true, Some(12)), 12, "an earlier tick asked for wins");
    }

    #[test]
    fn tick_wait_follows_next_tick_with_a_floor() {
        assert_eq!(tick_wait(false, Some(250)), 250);
        assert_eq!(tick_wait(false, Some(MIN_TICK_MS)), MIN_TICK_MS);
        assert_eq!(tick_wait(false, Some(0)), MIN_TICK_MS, "no busy spinning");
        assert_eq!(tick_wait(true, Some(1)), MIN_TICK_MS);
    }
}
