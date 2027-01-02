//! The top bar, like the HP Prime's title bar: tap the angle mode to switch RAD/DEG, the CAS mode
//! to switch EXACT/APPROX, and the time, date or battery to open the status panel. A lightning
//! mark beside the battery says power use is high (Settings > Power says why). On USB power the
//! battery has a mark of its own: an arrow into it while charging, a plug when not charging;
//! `full` instead of the percentage once the charger is done.

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Framebuffer, WIDTH};

use crate::font::LABEL;
use crate::system::{short_date, time, System};
use crate::{fill, icons, text, text_width, BAR_H};

/// Extra height below the bar that still counts as tapping it: 14 px is too thin for a finger.
pub const TOUCH_SLOP: i32 = 8;

/// What a tap on the top bar means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopBarHit {
    Angle,
    Cas,
    Status,
}

/// Where each part of the bar is, for drawing and hit-testing alike.
struct Layout {
    angle: Rectangle,
    cas: Rectangle,
    pct: Option<Rectangle>,
    battery: Option<Rectangle>,
    /// The charging or USB mark, left of the percentage.
    plug: Option<Rectangle>,
    /// The high-power mark, while [`crate::power::Monitor::warning`] has something.
    high: Option<Rectangle>,
    /// "EXAM" badge, in exam mode.
    exam: Option<Rectangle>,
}

const PAD: i32 = 4;
const TEXT_Y: i32 = (BAR_H - crate::font::LH) / 2;

fn layout(sys: &System) -> Layout {
    let st = MonoTextStyle::new(LABEL, sys.theme.ink);
    let mut x = WIDTH as i32 - 5;
    let mut battery = None;
    let mut pct = None;
    let mut plug = None;
    if let Some(b) = sys.battery {
        battery = Some(Rectangle::new(Point::new(x - 13, 0), Size::new(14, BAR_H as u32)));
        x -= 17;
        let w = text_width(&percent(b), st);
        pct = Some(Rectangle::new(Point::new(x - w, 0), Size::new(w as u32, BAR_H as u32)));
        x -= w;
        if mark(b).is_some() {
            plug = Some(Rectangle::new(Point::new(x - 7, 0), Size::new(5, BAR_H as u32)));
            x -= 7;
        }
        x -= 10;
    }
    let high = sys.power.warning().map(|_| {
        let r = Rectangle::new(Point::new(x - 5, 0), Size::new(5, BAR_H as u32));
        x -= 5 + 6;
        r
    });
    // Each mode gets the width of its widest value, so tapping it again hits the same place
    // (Prisme Sans is proportional: RAD and DEG differ).
    let widest = |a: &str, b: &str| text_width(a, st).max(text_width(b, st));
    let w = widest(crate::CasMode::Exact.short(), crate::CasMode::Approx.short());
    let cas = Rectangle::new(Point::new(x - w, 0), Size::new(w as u32, BAR_H as u32));
    x -= w + 8;
    let w = widest(crate::Angle::Rad.short(), crate::Angle::Deg.short());
    let angle = Rectangle::new(Point::new(x - w, 0), Size::new(w as u32, BAR_H as u32));
    x -= w + 8;
    let exam = sys.exam.then(|| {
        let w = text_width("EXAM", st) + 6;
        Rectangle::new(Point::new(x - w, 1), Size::new(w as u32, BAR_H as u32 - 3))
    });
    Layout { angle, cas, pct, battery, plug, high, exam }
}

/// The battery's text: its percentage, `full` when the charger is done. While charging the
/// percentage is the voltage's, which reads high (the G2 has no fuel gauge).
fn percent(b: prisme_hal::Battery) -> alloc::string::String {
    if b.full && !b.charging {
        "full".into()
    } else {
        alloc::format!("{}%", b.percent)
    }
}

/// The mark beside the battery: charging, or on USB power without charging (full shows as
/// text, no mark).
fn mark(b: prisme_hal::Battery) -> Option<icons::Bitmap> {
    match (b.charging, b.full, b.plugged) {
        (true, _, _) => Some(icons::CHARGING),
        (false, false, true) => Some(icons::PLUGGED),
        _ => None,
    }
}

/// Draw the bar across the top of the screen, with the screen's `title` centred between the
/// clock on the left and the modes on the right (shortened if it does not fit).
pub fn draw(fb: &mut Framebuffer, sys: &System, title: &str) {
    let t = sys.theme;
    let ink = MonoTextStyle::new(LABEL, t.ink);
    let muted = MonoTextStyle::new(LABEL, t.muted);
    fill(fb, Rectangle::new(Point::zero(), Size::new(WIDTH, BAR_H as u32)), t.paper);
    icons::draw(fb, icons::LOGO, Point::new(5, 3), t.ink, t.accent);
    let l = layout(sys);
    let right = l.exam.unwrap_or(l.angle).top_left.x;
    let mut left = 22;
    if let Some(c) = sys.clock {
        let x = text(fb, &time(&c), Point::new(24, TEXT_Y), ink);
        left = x;
        // The date only if the title still fits beside it (the title matters more).
        let date = short_date(&c);
        let with_date = x + 6 + text_width(&date, muted);
        let need = text_width(title, ink) + 12;
        if right - with_date >= need || title.is_empty() {
            left = text(fb, &date, Point::new(x + 6, TEXT_Y), muted);
        }
    }
    let px = right - left - 12;
    if px >= 15 && !title.is_empty() {
        let shown: alloc::string::String = if crate::font::width(title) > px {
            let n = crate::font::fit(title, px - crate::font::width(".")).max(1);
            title.chars().take(n).chain(core::iter::once('.')).collect()
        } else {
            title.into()
        };
        let w = text_width(&shown, ink);
        let x = (WIDTH as i32 - w) / 2;
        let x = x.clamp(left + 6, right - 6 - w);
        text(fb, &shown, Point::new(x, TEXT_Y), ink);
    }
    if let (Some(b), Some(body), Some(pct)) = (sys.battery, l.battery, l.pct) {
        // 12×7 outline, a 1 px tip, a fill proportional to charge (red when low).
        let outline = Rectangle::new(body.top_left + Point::new(0, 4), Size::new(12, 7));
        let _ = outline.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
        fill(fb, Rectangle::new(body.top_left + Point::new(12, 6), Size::new(1, 3)), t.ink);
        let shown = if b.full && !b.charging { 100 } else { b.percent.min(100) };
        let w = (shown as u32 * 8).div_ceil(100);
        let level = if b.percent <= 15 && !b.charging && !b.plugged { t.accent } else { t.ink };
        fill(fb, Rectangle::new(body.top_left + Point::new(2, 6), Size::new(w, 3)), level);
        text(fb, &percent(b), pct.top_left + Point::new(0, TEXT_Y), ink);
        if let (Some(bm), Some(r)) = (mark(b), l.plug) {
            icons::draw(fb, bm, r.top_left + Point::new(0, (BAR_H - 7) / 2), t.ink, t.ink);
        }
    }
    if let Some(r) = l.high {
        icons::draw(fb, icons::HIGH_POWER, r.top_left + Point::new(0, (BAR_H - 8) / 2), t.accent, t.accent);
    }
    text(fb, sys.cas.short(), l.cas.top_left + Point::new(0, TEXT_Y), muted);
    text(fb, sys.angle.short(), l.angle.top_left + Point::new(0, TEXT_Y), muted);
    if let Some(r) = l.exam {
        fill(fb, r, t.accent);
        text(fb, "EXAM", r.top_left + Point::new(3, TEXT_Y - 1), MonoTextStyle::new(LABEL, t.paper));
    }

    let _ = Line::new(Point::new(0, BAR_H - 1), Point::new(WIDTH as i32 - 1, BAR_H - 1))
        .into_styled(PrimitiveStyle::with_stroke(t.hair, 1))
        .draw(fb);
}

/// What a tap at (x, y) on the bar does, if anything.
pub fn hit(sys: &System, x: u16, y: u16) -> Option<TopBarHit> {
    let (x, y) = (x as i32, y as i32);
    if y >= BAR_H + TOUCH_SLOP {
        return None;
    }
    let l = layout(sys);
    let within = |r: Rectangle| x >= r.top_left.x - PAD && x < r.top_left.x + r.size.width as i32 + PAD;
    if within(l.angle) {
        Some(TopBarHit::Angle)
    } else if within(l.cas) {
        Some(TopBarHit::Cas)
    } else if y < BAR_H {
        // Everything else on the bar — time, date, battery — opens the status panel. No slop
        // here: it would steal taps from the top edge of the content below.
        Some(TopBarHit::Status)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Angle;
    use prisme_hal::Battery;

    fn sys() -> System {
        System {
            battery: Some(Battery { percent: 87, charging: false, plugged: false, full: false }),
            ..System::default()
        }
    }

    #[test]
    fn modes_are_tappable_and_the_rest_opens_the_panel() {
        let s = sys();
        let l = layout(&s);
        let mid = |r: Rectangle| (r.center().x as u16, 6);
        let (ax, ay) = mid(l.angle);
        assert_eq!(hit(&s, ax, ay), Some(TopBarHit::Angle));
        let (cx, cy) = mid(l.cas);
        assert_eq!(hit(&s, cx, cy), Some(TopBarHit::Cas));
        assert_eq!(hit(&s, 30, 6), Some(TopBarHit::Status), "time");
        assert_eq!(hit(&s, 315, 6), Some(TopBarHit::Status), "battery");
        assert_eq!(hit(&s, ax, (BAR_H + TOUCH_SLOP - 1) as u16), Some(TopBarHit::Angle), "slop below the bar");
        assert_eq!(hit(&s, ax, 60), None, "content");
        assert_eq!(hit(&s, 30, (BAR_H + 2) as u16), None, "no slop outside the mode targets");
    }

    #[test]
    fn modes_stay_put_when_they_change() {
        // Proportional text: each mode keeps the slot of its widest value, so a second tap in
        // the same place toggles it back.
        let mut s = sys();
        let before = layout(&s);
        s.angle = Angle::Deg;
        s.cas = crate::CasMode::Approx;
        let after = layout(&s);
        assert_eq!((after.angle, after.cas), (before.angle, before.cas));
    }

    #[test]
    fn the_battery_shows_charging_usb_and_full() {
        let b = |charging, plugged, full| Battery { percent: 87, charging, plugged, full };
        assert_eq!((percent(b(false, false, false)), mark(b(false, false, false))), ("87%".into(), None));
        assert_eq!((percent(b(true, true, false)), mark(b(true, true, false))), ("87%".into(), Some(icons::CHARGING)));
        assert_eq!((percent(b(false, true, true)), mark(b(false, true, true))), ("full".into(), None));
        assert_eq!((percent(b(false, true, false)), mark(b(false, true, false))), ("87%".into(), Some(icons::PLUGGED)));
        // The mark takes room left of the percentage: the modes move, nothing overlaps.
        let on_usb = System { battery: Some(b(true, true, false)), ..System::default() };
        let l = layout(&on_usb);
        let (plug, pct) = (l.plug.unwrap(), l.pct.unwrap());
        assert!(plug.top_left.x + plug.size.width as i32 <= pct.top_left.x, "{plug:?} {pct:?}");
        assert!(l.cas.top_left.x + l.cas.size.width as i32 <= plug.top_left.x);
        // Drawn without a panic, the mark in ink.
        let mut fb = Framebuffer::new();
        draw(&mut fb, &on_usb, "Home");
    }
}
