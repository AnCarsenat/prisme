//! Numeric root finding, as HP's Solve app does it: start from the value the variable holds (the
//! guess), and say how good the answer is.
//!
//! - [`solve`]: one equation f(x) = 0. Damped Newton from the guess (numeric derivative); the
//!   moment two iterates have opposite signs the root is bracketed and bisection finishes it,
//!   which cannot diverge. If Newton stalls (a flat spot, a local minimum of |f|), an outward
//!   search from the guess looks for a sign change. The answer is a [`Kind::Zero`], a
//!   [`Kind::SignReversal`] (f changes sign but does not get small: a pole or a jump, like
//!   1/x at 0), a [`Kind::Extremum`] (|f| has a minimum that is not 0, like x²+1 at 0), or
//!   no solution.
//! - [`solve_system`]: n equations in n unknowns. Newton on the system with a numeric Jacobian,
//!   each step solved by Gaussian elimination and damped until the residual shrinks.
//!
//! The functions return `None` where they are undefined (ln of a negative number, a division
//! by zero); the solvers step around such points.

use alloc::vec;
use alloc::vec::Vec;

use crate::linear;

/// How good a solution is, in HP's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// f(x) = 0 to working precision.
    Zero,
    /// f changes sign at x without getting small: a discontinuity, not a root.
    SignReversal,
    /// |f| has a local minimum at x that is not zero: the nearest thing to a root.
    Extremum,
}

impl Kind {
    pub fn message(self) -> &'static str {
        match self {
            Kind::Zero => "Zero",
            Kind::SignReversal => "Sign reversal",
            Kind::Extremum => "Extremum",
        }
    }
}

/// A solution: where, and what kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Root {
    pub x: f64,
    pub kind: Kind,
}

/// Newton iterations before giving up on them.
const NEWTON_STEPS: usize = 100;
/// Step halvings per Newton step before calling it a stall.
const HALVINGS: usize = 50;
/// Points tried each way by the outward search: steps from 1/100 of the scale, growing by 1.5,
/// reach about 10^12 times the scale.
const SEARCH_STEPS: usize = 80;
/// Beyond this, the iterates are running away.
const FAR: f64 = 1e15;

fn ok(v: Option<f64>) -> Option<f64> {
    v.filter(|v| v.is_finite())
}

fn scale(x: f64) -> f64 {
    libm::fabs(x).max(1.0)
}

/// The derivative at x by central differences, or one-sided ones next to where f is undefined.
fn derivative(f: &dyn Fn(f64) -> Option<f64>, x: f64, fx: f64) -> Option<f64> {
    let h = 1e-7 * scale(x);
    match (ok(f(x + h)), ok(f(x - h))) {
        (Some(a), Some(b)) => Some((a - b) / (2.0 * h)),
        (Some(a), None) => Some((a - fx) / h),
        (None, Some(b)) => Some((fx - b) / h),
        (None, None) => None,
    }
}

/// A defined point near `x`, if `x` itself is not one (a guess at a pole, or at 0 for ln).
fn defined_near(f: &dyn Fn(f64) -> Option<f64>, x: f64) -> Option<(f64, f64)> {
    if let Some(v) = ok(f(x)) {
        return Some((x, v));
    }
    let mut d = 1e-6 * scale(x);
    for _ in 0..60 {
        for p in [x + d, x - d] {
            if let Some(v) = ok(f(p)) {
                return Some((p, v));
            }
        }
        d *= 2.0;
    }
    None
}

/// Shrink a bracket `[a, b]` (f(a), f(b) of opposite signs) to where the sign changes, and say
/// whether f got small there (a zero) or not (a sign reversal).
fn bisect(f: &dyn Fn(f64) -> Option<f64>, mut a: f64, mut fa: f64, mut b: f64, mut fb: f64) -> Root {
    let start = libm::fabs(fa).min(libm::fabs(fb));
    for k in 0..2400 {
        if fa == 0.0 {
            return Root { x: a, kind: Kind::Zero };
        }
        if fb == 0.0 {
            return Root { x: b, kind: Kind::Zero };
        }
        let mid = a + (b - a) / 2.0;
        if mid == a || mid == b {
            break;
        }
        // A secant point every other step when it falls well inside, else the midpoint: fast on
        // smooth functions, and the bracket still at least halves every two steps.
        let sec = b - fb * (b - a) / (fb - fa);
        let inner = libm::fabs(b - a) * 0.05;
        let inside = sec.is_finite() && sec > a.min(b) + inner && sec < a.max(b) - inner;
        let mut m = if k % 2 == 0 && inside { sec } else { mid };
        let mut fm = ok(f(m));
        if fm.is_none() && m != mid {
            m = mid;
            fm = ok(f(m));
        }
        let (m, fm) = match fm {
            Some(v) => (m, v),
            // Undefined inside the bracket: try either side of the midpoint.
            None => match [a + (b - a) * 0.25, a + (b - a) * 0.75].into_iter().find_map(|p| ok(f(p)).map(|v| (p, v))) {
                Some(p) => p,
                None => return Root { x: mid, kind: Kind::SignReversal },
            },
        };
        if (fm < 0.0) == (fa < 0.0) {
            a = m;
            fa = fm;
        } else {
            b = m;
            fb = fm;
        }
    }
    let (x, fx) = if libm::fabs(fa) <= libm::fabs(fb) { (a, fa) } else { (b, fb) };
    let small = libm::fabs(fx);
    let kind = if small < 1e-12 || small < 1e-6 * start { Kind::Zero } else { Kind::SignReversal };
    Root { x, kind }
}

/// Look outward from x, both ways, for a sign change; bisect the first one found.
fn search(f: &dyn Fn(f64) -> Option<f64>, x: f64, fx: f64) -> Option<Root> {
    let mut d = 1e-2 * scale(x);
    // The last defined point each way.
    let mut last = [(x, fx), (x, fx)];
    for _ in 0..SEARCH_STEPS {
        for (side, sign) in [(0, 1.0), (1, -1.0)] {
            let p = x + sign * d;
            let Some(v) = ok(f(p)) else { continue };
            let (q, w) = last[side];
            if v == 0.0 {
                return Some(Root { x: p, kind: Kind::Zero });
            }
            if (v < 0.0) != (w < 0.0) {
                let (a, fa, b, fb) = if q < p { (q, w, p, v) } else { (p, v, q, w) };
                return Some(bisect(f, a, fa, b, fb));
            }
            last[side] = (p, v);
        }
        d *= 1.5;
    }
    None
}

/// Round x to fewer digits when that is at least as good a root: 1.9999999999999998 → 2.
fn polish(f: &dyn Fn(f64) -> Option<f64>, x: f64) -> f64 {
    let Some(fx) = ok(f(x)) else { return x };
    let fx = libm::fabs(fx);
    if libm::fabs(x) < 1e-10 && ok(f(0.0)).is_some_and(|v| libm::fabs(v) <= fx) {
        return 0.0;
    }
    if x == 0.0 {
        return x;
    }
    // On a grid finer than the screen shows, when no worse: the bottom of x² + 1 at 3E-9 is 0.
    for step in [1e-8, 1e-10] {
        let g = step * scale(x);
        let r = libm::round(x / g) * g;
        if r != x && ok(f(r)).is_some_and(|v| libm::fabs(v) <= fx) {
            return r;
        }
    }
    let mag = libm::floor(libm::log10(libm::fabs(x))) as i32;
    for digits in [10, 11, 12] {
        let s = digits - 1 - mag;
        let r = if s >= 0 {
            libm::round(x * libm::pow(10.0, s as f64)) / libm::pow(10.0, s as f64)
        } else {
            libm::round(x / libm::pow(10.0, -s as f64)) * libm::pow(10.0, -s as f64)
        };
        // At 12 digits (what the screen shows) the rounding is only display noise.
        if r != x && ok(f(r)).is_some_and(|v| libm::fabs(v) <= fx || digits == 12) {
            return r;
        }
    }
    x
}

/// Solve f(x) = 0 from `guess`. `None`: no solution found.
pub fn solve(f: &dyn Fn(f64) -> Option<f64>, guess: f64) -> Option<Root> {
    let root = solve_raw(f, guess)?;
    let x = if root.kind == Kind::SignReversal { root.x } else { polish(f, root.x) };
    Some(Root { x, ..root })
}

fn solve_raw(f: &dyn Fn(f64) -> Option<f64>, guess: f64) -> Option<Root> {
    let guess = if guess.is_finite() { guess } else { 0.0 };
    let (mut x, mut fx) = defined_near(f, guess)?;
    let start = libm::fabs(fx);
    // Newton, damped: a step is halved until |f| goes down.
    let mut stalled = false;
    for _ in 0..NEWTON_STEPS {
        if fx == 0.0 {
            return Some(Root { x, kind: Kind::Zero });
        }
        let d = match derivative(f, x, fx) {
            Some(d) if d != 0.0 && d.is_finite() => d,
            _ => {
                stalled = true;
                break;
            }
        };
        let step = fx / d;
        let mut lambda = 1.0;
        let mut next = None;
        for _ in 0..HALVINGS {
            let xn = x - lambda * step;
            if let Some(fxn) = ok(f(xn)) {
                if fxn != 0.0 && (fxn < 0.0) != (fx < 0.0) {
                    let (a, fa, b, fb) = if x < xn { (x, fx, xn, fxn) } else { (xn, fxn, x, fx) };
                    return Some(bisect(f, a, fa, b, fb));
                }
                if libm::fabs(fxn) < libm::fabs(fx) {
                    next = Some((xn, fxn));
                    break;
                }
            }
            lambda /= 2.0;
        }
        let Some((xn, fxn)) = next else {
            stalled = true;
            break;
        };
        let moved = libm::fabs(xn - x);
        x = xn;
        fx = fxn;
        if libm::fabs(x) > FAR {
            break;
        }
        if moved <= 1e-15 * scale(x) {
            stalled = true;
            break;
        }
    }
    // Small enough without a sign change: a double root (x² at 0) reached from one side.
    let tiny = libm::fabs(fx) < 1e-20 || libm::fabs(fx) < 1e-14 * start;
    if tiny && libm::fabs(x) <= FAR {
        return Some(Root { x, kind: Kind::Zero });
    }
    // Look for a sign change around the guess (where the user expects an answer), then around
    // where Newton stopped.
    if let Some(r) = search(f, guess, ok(f(guess)).unwrap_or(fx)).or_else(|| search(f, x, fx)) {
        return Some(r);
    }
    if stalled && libm::fabs(x) <= FAR {
        // Flat: a local minimum of |f|, if the derivative vanishes there.
        let d = derivative(f, x, fx).unwrap_or(f64::NAN);
        if libm::fabs(d) < 1e-5 * scale(fx) {
            return Some(Root { x, kind: Kind::Extremum });
        }
    }
    None
}

/// Solve F(x) = 0 for n unknowns from `guess` (F gives n values). `None`: no solution found.
pub fn solve_system(f: &dyn Fn(&[f64]) -> Option<Vec<f64>>, guess: &[f64]) -> Option<Vec<f64>> {
    let n = guess.len();
    let norm = |v: &[f64]| v.iter().map(|e| e * e).sum::<f64>();
    let eval = |x: &[f64]| f(x).filter(|v| v.len() == n && v.iter().all(|e| e.is_finite()));
    let mut x = guess.to_vec();
    let mut fx = eval(&x)?;
    for _ in 0..NEWTON_STEPS {
        let r = norm(&fx);
        if r == 0.0 {
            break;
        }
        // The Jacobian, column by column.
        let mut jac = vec![vec![0.0; n + 1]; n];
        for j in 0..n {
            let h = 1e-7 * scale(x[j]);
            let mut xp = x.clone();
            xp[j] += h;
            let mut xm = x.clone();
            xm[j] -= h;
            let (col, h2) = match (eval(&xp), eval(&xm)) {
                (Some(a), Some(b)) => (a.iter().zip(&b).map(|(a, b)| a - b).collect::<Vec<_>>(), 2.0 * h),
                (Some(a), None) => (a.iter().zip(&fx).map(|(a, b)| a - b).collect(), h),
                (None, Some(b)) => (fx.iter().zip(&b).map(|(a, b)| a - b).collect(), h),
                (None, None) => return None,
            };
            for i in 0..n {
                jac[i][j] = col[i] / h2;
            }
        }
        // Newton's step, damped until the residual shrinks.
        let mut aug = jac.clone();
        for (row, v) in aug.iter_mut().zip(&fx) {
            row[n] = -v;
        }
        let mut next = None;
        if let linear::Solution::One(step) = linear::solve(aug) {
            let mut lambda = 1.0;
            for _ in 0..HALVINGS {
                let xn: Vec<f64> = x.iter().zip(&step).map(|(a, s)| a + lambda * s).collect();
                if let Some(fxn) = eval(&xn) {
                    if norm(&fxn) < r {
                        next = Some((xn, fxn));
                        break;
                    }
                }
                lambda /= 2.0;
            }
        }
        // Singular Jacobian or no progress: Levenberg-Marquardt steps, (JᵀJ + μI)·δ = −JᵀF,
        // from nearly Newton to nearly steepest descent.
        if next.is_none() {
            let jtj: Vec<Vec<f64>> =
                (0..n).map(|a| (0..n).map(|b| (0..n).map(|i| jac[i][a] * jac[i][b]).sum()).collect()).collect();
            let jtf: Vec<f64> = (0..n).map(|a| (0..n).map(|i| jac[i][a] * fx[i]).sum()).collect();
            let diag = (0..n).map(|a| jtj[a][a]).fold(0.0f64, f64::max).max(1e-12);
            let mut mu = 1e-6 * diag;
            for _ in 0..24 {
                let m: Vec<Vec<f64>> = (0..n)
                    .map(|a| {
                        let mut row: Vec<f64> = (0..n).map(|b| jtj[a][b] + if a == b { mu } else { 0.0 }).collect();
                        row.push(-jtf[a]);
                        row
                    })
                    .collect();
                if let linear::Solution::One(step) = linear::solve(m) {
                    let xn: Vec<f64> = x.iter().zip(&step).map(|(a, s)| a + s).collect();
                    if let Some(fxn) = eval(&xn) {
                        if norm(&fxn) < r {
                            next = Some((xn, fxn));
                            break;
                        }
                    }
                }
                mu *= 10.0;
            }
        }
        let Some((xn, fxn)) = next else { break };
        let moved = x.iter().zip(&xn).all(|(a, b)| libm::fabs(a - b) <= 1e-15 * scale(*b));
        x = xn;
        fx = fxn;
        if moved {
            break;
        }
    }
    let size = x.iter().map(|v| scale(*v)).fold(1.0, f64::max);
    (libm::sqrt(norm(&fx)) < 1e-9 * size).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        libm::fabs(a - b) <= 1e-9 * scale(b)
    }

    fn root(f: impl Fn(f64) -> f64, guess: f64) -> Option<Root> {
        solve(&|x| Some(f(x)), guess)
    }

    #[test]
    fn polynomials() {
        let r = root(|x| x * x - 4.0, 1.0).unwrap();
        assert_eq!(r, Root { x: 2.0, kind: Kind::Zero });
        assert_eq!(root(|x| x * x - 4.0, -5.0).unwrap().x, -2.0, "the root near the guess");
        let r = root(|x| x * x * x - 2.0 * x - 5.0, 2.0).unwrap();
        assert!(close(r.x, 2.0945514815423265), "{r:?}");
        assert_eq!(r.kind, Kind::Zero);
        // A double root, reached from one side, without a sign change.
        let r = root(|x| (x - 1.0) * (x - 1.0), 3.0).unwrap();
        assert!(libm::fabs(r.x - 1.0) < 1e-6 && r.kind == Kind::Zero, "{r:?}");
        // From a flat spot (f'(0) = 0) the search finds a sign change.
        let r = root(|x| x * x - 9.0, 0.0).unwrap();
        assert_eq!(libm::fabs(r.x), 3.0);
        // Far from the guess and steep.
        let r = root(|x| libm::pow(x, 7.0) - 1e10, 1.0).unwrap();
        assert!(close(r.x, libm::pow(1e10, 1.0 / 7.0)), "{r:?}");
    }

    #[test]
    fn trigonometry_in_both_angle_modes() {
        // sin(x) = 0.5 near 0.4 rad, and near 25 degrees.
        let r = root(|x| libm::sin(x) - 0.5, 0.4).unwrap();
        assert!(close(r.x, core::f64::consts::PI / 6.0), "{r:?}");
        let deg = |x: f64| libm::sin(x * core::f64::consts::PI / 180.0) - 0.5;
        let r = root(deg, 25.0).unwrap();
        assert_eq!(r.x, 30.0, "polished to the round answer");
        let r = root(deg, 140.0).unwrap();
        assert!(close(r.x, 150.0), "the other solution, near its guess: {r:?}");
        let r = root(|x| libm::cos(x) - x, 1.0).unwrap();
        assert!(close(r.x, 0.7390851332151607), "{r:?}");
    }

    #[test]
    fn no_root() {
        // x² + 1 has no real root: its minimum, as HP reports it.
        let r = root(|x| x * x + 1.0, 3.0).unwrap();
        assert_eq!(r.kind, Kind::Extremum);
        assert_eq!(r.x, 0.0, "{r:?}");
        // Undefined everywhere below 0 and never zero: nothing.
        assert_eq!(solve(&|x: f64| (x >= 0.0).then(|| libm::sqrt(x) + 1.0), 4.0), None);
        // Undefined everywhere.
        assert_eq!(solve(&|_| None, 1.0), None);
        // A constant.
        let r = root(|_| 3.0, 1.0);
        assert!(r.is_none() || r.unwrap().kind == Kind::Extremum, "{r:?}");
    }

    #[test]
    fn discontinuities() {
        // 1/x changes sign at 0 without a root: a sign reversal, not a zero.
        let r = solve(&|x| (x != 0.0).then_some(1.0 / x), 1.0).unwrap();
        assert_eq!(r.kind, Kind::SignReversal);
        assert!(libm::fabs(r.x) < 1e-6, "{r:?}");
        // A jump.
        let r = root(|x| if x < 1.0 { -1.0 } else { 1.0 }, 0.3).unwrap();
        assert_eq!(r.kind, Kind::SignReversal);
        assert!(close(r.x, 1.0), "{r:?}");
        // tan(x) = 1 near a pole: the root, not the pole.
        let r = root(|x| libm::tan(x) - 1.0, 1.0).unwrap();
        assert!(close(r.x, core::f64::consts::FRAC_PI_4) && r.kind == Kind::Zero, "{r:?}");
        // A guess where f is undefined: start next to it.
        let r = solve(&|x| (x > 0.0).then(|| libm::log(x) - 1.0), 0.0).unwrap();
        assert!(close(r.x, core::f64::consts::E), "{r:?}");
    }

    #[test]
    fn systems() {
        // x + y = 3, x − y = 1.
        let f = |v: &[f64]| Some(vec![v[0] + v[1] - 3.0, v[0] - v[1] - 1.0]);
        let x = solve_system(&f, &[0.0, 0.0]).unwrap();
        assert!(close(x[0], 2.0) && close(x[1], 1.0), "{x:?}");
        // A circle and a line: x² + y² = 25, y = x + 1, from near (3, 4).
        let f = |v: &[f64]| Some(vec![v[0] * v[0] + v[1] * v[1] - 25.0, v[1] - v[0] - 1.0]);
        let x = solve_system(&f, &[2.0, 2.0]).unwrap();
        assert!(close(x[0], 3.0) && close(x[1], 4.0), "{x:?}");
        // Parallel lines: no solution.
        let f = |v: &[f64]| Some(vec![v[0] + v[1] - 1.0, v[0] + v[1] - 2.0]);
        assert_eq!(solve_system(&f, &[0.0, 0.0]), None);
        // No real intersection: x² + y² = 1 and y = 3.
        let f = |v: &[f64]| Some(vec![v[0] * v[0] + v[1] * v[1] - 1.0, v[1] - 3.0]);
        assert_eq!(solve_system(&f, &[0.5, 0.5]), None);
        // Three unknowns.
        let f = |v: &[f64]| Some(vec![v[0] * v[1] - 6.0, v[1] + v[2] - 5.0, v[0] - v[2]]);
        let x = solve_system(&f, &[1.0, 1.0, 1.0]).unwrap();
        assert!(f(&x).unwrap().iter().all(|e| libm::fabs(*e) < 1e-9), "{x:?}");
    }
}
