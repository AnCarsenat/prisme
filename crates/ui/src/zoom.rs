//! Plot zoom on both axes, on x only or on y only, the same in every plotting app: the axes a
//! zoom acts on ([`Axes`]), which of them a pinch zooms ([`Axes::for_pinch`]), and one axis'
//! range scaled around a point without ever flipping or collapsing ([`range`]).

/// Which axes a zoom (the + and − keys, a pinch) scales.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axes {
    /// From the pinch: fingers spread side by side zoom x, one above the other zoom y,
    /// diagonally both ([`Axes::for_pinch`]). The keys zoom both.
    #[default]
    Auto,
    /// x and y together.
    Both,
    /// x only.
    X,
    /// y only.
    Y,
}

/// A finger spread within this of the horizontal (or vertical) zooms that axis only: tan 30°,
/// in thousandths.
const TAN_30_MILLI: u32 = 577;

/// The narrowest range an axis zooms in to, relative to the size of its numbers: further in,
/// f64 no longer tells neighbouring pixels apart.
const MIN_REL_SPAN: f64 = 1e-9;
/// The narrowest range near 0.
const MIN_SPAN: f64 = 1e-9;
/// The widest range an axis zooms out to.
const MAX_SPAN: f64 = 1e12;

impl Axes {
    /// The next mode, for a key or menu line that cycles: Auto, X&Y, X, Y, Auto...
    pub fn next(self) -> Axes {
        match self {
            Axes::Auto => Axes::Both,
            Axes::Both => Axes::X,
            Axes::X => Axes::Y,
            Axes::Y => Axes::Auto,
        }
    }

    /// Short name: "auto", "x&y", "x", "y".
    pub fn name(self) -> &'static str {
        match self {
            Axes::Auto => "auto",
            Axes::Both => "x&y",
            Axes::X => "x",
            Axes::Y => "y",
        }
    }

    /// The axes a key zooms: both in Auto (a key has no direction).
    pub fn for_key(self) -> (bool, bool) {
        match self {
            Axes::Auto | Axes::Both => (true, true),
            Axes::X => (true, false),
            Axes::Y => (false, true),
        }
    }

    /// The axes a pinch step zooms. In Auto, from the fingers' `spread` (horizontal, vertical
    /// distance between them, [`prisme_hal::Event::Pinch`]): the line through the two fingers
    /// within 30° of the horizontal zooms x only, within 30° of the vertical y only, otherwise
    /// both; no spread (the simulator's wheel) zooms both. The line through the fingers, not
    /// the step's change: it is tens of pixels long, so a pixel of jitter does not turn it,
    /// while a step's change is a few pixels.
    pub fn for_pinch(self, spread: (u16, u16)) -> (bool, bool) {
        if self != Axes::Auto {
            return self.for_key();
        }
        let (w, h) = (spread.0 as u32, spread.1 as u32);
        if h * 1000 <= w * TAN_30_MILLI && w > 0 {
            (true, false)
        } else if w * 1000 <= h * TAN_30_MILLI && h > 0 {
            (false, true)
        } else {
            (true, true)
        }
    }
}

/// The range `min..max` scaled by `factor` (below 1: zoom in) around `c`, which stays where it
/// is on screen. The result is never flipped nor narrower or wider than an f64 plot can show:
/// past those limits the range stops at the limit, still around `c`. A factor that is not a
/// positive number changes nothing.
pub fn range(min: f64, max: f64, factor: f64, c: f64) -> (f64, f64) {
    let span = max - min;
    if !(factor > 0.0 && factor.is_finite() && span > 0.0 && span.is_finite()) {
        return (min, max);
    }
    let floor = MIN_SPAN.max(MIN_REL_SPAN * libm::fabs(c).max(libm::fabs(min)).max(libm::fabs(max)));
    let want = (span * factor).clamp(floor.min(span), MAX_SPAN.max(span));
    let f = want / span;
    (c - (c - min) * f, c + (max - c) * f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pinch_direction_picks_the_axes() {
        let a = Axes::Auto;
        assert_eq!(a.for_pinch((80, 0)), (true, false), "side by side: x");
        assert_eq!(a.for_pinch((80, 40)), (true, false), "26.6° from the horizontal: x");
        assert_eq!(a.for_pinch((0, 80)), (false, true), "one above the other: y");
        assert_eq!(a.for_pinch((40, 80)), (false, true), "26.6° from the vertical: y");
        assert_eq!(a.for_pinch((60, 60)), (true, true), "diagonal: both");
        assert_eq!(a.for_pinch((80, 50)), (true, true), "32° from the horizontal: both");
        assert_eq!(a.for_pinch((0, 0)), (true, true), "no direction (wheel): both");
        // An explicit mode wins over the direction.
        assert_eq!(Axes::Both.for_pinch((80, 0)), (true, true));
        assert_eq!(Axes::X.for_pinch((0, 80)), (true, false));
        assert_eq!(Axes::Y.for_pinch((80, 0)), (false, true));
        assert_eq!(Axes::Auto.for_key(), (true, true));
    }

    #[test]
    fn modes_cycle() {
        let mut m = Axes::default();
        let mut seen = [""; 4];
        for s in &mut seen {
            *s = m.name();
            m = m.next();
        }
        assert_eq!(seen, ["auto", "x&y", "x", "y"]);
        assert_eq!(m, Axes::Auto);
    }

    #[test]
    fn a_range_scales_around_its_point() {
        assert_eq!(range(-10.0, 10.0, 0.5, 0.0), (-5.0, 5.0));
        assert_eq!(range(-10.0, 10.0, 2.0, 0.0), (-20.0, 20.0));
        let (a, b) = range(-10.0, 10.0, 0.5, 4.0);
        assert_eq!((a, b), (-3.0, 7.0), "4 stays at the same fraction of the range");
    }

    #[test]
    fn a_range_never_flips_or_collapses() {
        for f in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(range(-1.0, 1.0, f, 0.0), (-1.0, 1.0), "factor {f}");
        }
        // Zooming in forever stops at the narrowest range, around the point.
        let (mut a, mut b) = (-10.0, 10.0);
        for _ in 0..200 {
            (a, b) = range(a, b, 0.5, 3.0);
        }
        assert!(b > a && b - a >= MIN_SPAN * 3.0 * 0.999, "{a}..{b}");
        assert!(a <= 3.0 && 3.0 <= b);
        // And zooming out forever at the widest.
        let (mut a, mut b) = (-10.0, 10.0);
        for _ in 0..200 {
            (a, b) = range(a, b, 2.0, 0.0);
        }
        assert!((b - a - MAX_SPAN).abs() < 1.0, "{a}..{b}");
    }
}
