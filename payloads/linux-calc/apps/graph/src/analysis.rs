//! Numeric analysis of y = f(x), like the HP Prime's Plot → Fcn menu: root, intersection,
//! extremum, slope, y-intercept, signed area. Everything searches near a starting x and inside a
//! range, and returns `None` rather than a wrong answer.

/// A function that may be undefined at some x.
pub type F<'a> = &'a dyn Fn(f64) -> Option<f64>;

/// Bisection on [a, b], given f(a) and f(b) of opposite signs.
fn bisect(f: F, mut a: f64, mut b: f64) -> Option<f64> {
    let mut fa = f(a)?;
    for _ in 0..80 {
        let m = (a + b) / 2.0;
        let fm = f(m)?;
        if fm == 0.0 {
            return Some(m);
        }
        if (fa < 0.0) == (fm < 0.0) {
            a = m;
            fa = fm;
        } else {
            b = m;
        }
    }
    Some((a + b) / 2.0)
}

/// The zero of `f` nearest to `x0` within [lo, hi], scanning outwards in `n` steps per side. A
/// sign change across a jump (1/x at 0) is rejected: there |f| grows instead of vanishing.
pub fn root_near(f: F, x0: f64, lo: f64, hi: f64, n: usize) -> Option<f64> {
    let step = (hi - lo) / n as f64;
    if f(x0) == Some(0.0) {
        return Some(x0);
    }
    let try_interval = |a: f64, b: f64| -> Option<f64> {
        let (fa, fb) = (f(a)?, f(b)?);
        if fa == 0.0 {
            return Some(a);
        }
        if (fa < 0.0) != (fb < 0.0) {
            let r = bisect(f, a.min(b), a.max(b))?;
            // A real zero, not a pole: f(r) is small compared with the endpoints.
            if libm::fabs(f(r)?) <= 1e-6 * (1.0 + libm::fabs(fa).max(libm::fabs(fb))) {
                return Some(r);
            }
        }
        None
    };
    for k in 0..n {
        let (r0, r1) = (x0 + k as f64 * step, x0 + (k + 1) as f64 * step);
        let (l0, l1) = (x0 - k as f64 * step, x0 - (k + 1) as f64 * step);
        let right = if r1 <= hi { try_interval(r0, r1) } else { None };
        let left = if l1 >= lo { try_interval(l1, l0) } else { None };
        match (left, right) {
            (Some(a), Some(b)) => return Some(if x0 - a <= b - x0 { a } else { b }),
            (Some(a), None) => return Some(a),
            (None, Some(b)) => return Some(b),
            _ => {}
        }
    }
    None
}

/// Derivative by central difference.
pub fn slope(f: F, x: f64) -> Option<f64> {
    let h = 1e-5 * (1.0 + libm::fabs(x));
    Some((f(x + h)? - f(x - h)?) / (2.0 * h))
}

/// Nearest point where the slope is zero; `true` for a maximum.
pub fn extremum_near(f: F, x0: f64, lo: f64, hi: f64, n: usize) -> Option<(f64, bool)> {
    let d = |x: f64| slope(f, x);
    let x = root_near(&d, x0, lo, hi, n)?;
    let h = 1e-3 * (1.0 + libm::fabs(x));
    let curvature = f(x + h)? - 2.0 * f(x)? + f(x - h)?;
    Some((x, curvature < 0.0))
}

/// Signed area between a and b (composite Simpson, 1000 intervals).
pub fn area(f: F, a: f64, b: f64) -> Option<f64> {
    const N: usize = 1000;
    let h = (b - a) / N as f64;
    let mut sum = f(a)? + f(b)?;
    for k in 1..N {
        sum += f(a + k as f64 * h)? * if k % 2 == 1 { 4.0 } else { 2.0 };
    }
    Some(sum * h / 3.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        libm::fabs(a - b) < 1e-7
    }

    #[test]
    fn roots_nearest_first() {
        let f = |x: f64| Some(x * x - 4.0);
        assert!(close(root_near(&f, 1.0, -10.0, 10.0, 400).unwrap(), 2.0));
        assert!(close(root_near(&f, -0.5, -10.0, 10.0, 400).unwrap(), -2.0));
        let g = |x: f64| Some(libm::sin(x));
        assert!(close(root_near(&g, 3.0, -10.0, 10.0, 400).unwrap(), core::f64::consts::PI));
    }

    #[test]
    fn poles_are_not_roots() {
        let f = |x: f64| if x == 0.0 { None } else { Some(1.0 / x) };
        assert_eq!(root_near(&f, 0.3, -10.0, 10.0, 400), None);
        let none = |x: f64| Some(x * x + 1.0);
        assert_eq!(root_near(&none, 0.0, -10.0, 10.0, 400), None);
    }

    #[test]
    fn extrema_slope_area() {
        let f = |x: f64| Some(x * x - 2.0 * x);
        let (x, max) = extremum_near(&f, 3.0, -10.0, 10.0, 400).unwrap();
        assert!(libm::fabs(x - 1.0) < 1e-5 && !max, "minimum at x = 1");
        assert!(libm::fabs(slope(&f, 2.0).unwrap() - 2.0) < 1e-6);
        let g = |x: f64| Some(x * x);
        assert!(close(area(&g, 0.0, 3.0).unwrap(), 9.0));
    }
}
