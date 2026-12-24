//! The statistics, apart from any screen: one-variable summaries with frequencies, two-variable
//! summaries, and the regression models of HP's Statistics 2Var app.
//!
//! **Quartiles.** Q1 and Q3 are the medians of the lower and upper halves of the sorted data; when
//! the count is odd the median itself is in neither half. This is the method of the HP Prime's
//! Statistics 1Var app (and of the TI-83/84): for 1..7, Q1 = 2 and Q3 = 6; for 1..8, Q1 = 2.5 and
//! Q3 = 6.5. With a single value, Q1 = Q3 = that value.
//!
//! **Frequencies** must be whole numbers ≥ 0; a value counts as many times as its frequency.
//!
//! **R²** is the coefficient of determination of the chosen fit. Fits made linear by a change of
//! variable (logarithmic, exponential, power, exponent, inverse) report r² of the transformed
//! data, as the HP Prime and TI calculators do; polynomial fits report 1 − SSres/SStot.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// A one-variable summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneVar {
    /// The count: the sum of the frequencies.
    pub n: f64,
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
    /// Σx and Σx², frequencies included.
    pub sum: f64,
    pub sum2: f64,
    pub mean: f64,
    /// Sample (n − 1) and population (n) standard deviations; NaN for the sample one when n < 2.
    pub s: f64,
    pub sigma: f64,
    /// Sample and population variances.
    pub var_s: f64,
    pub var_p: f64,
}

/// Summary of `x`, each value counted `freq[i]` times (all once without frequencies). Values
/// past the end of the frequency column are left out, as on HP OS.
pub fn one_var(x: &[f64], freq: Option<&[f64]>) -> Result<OneVar, &'static str> {
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(x.len());
    for (i, &v) in x.iter().enumerate() {
        let f = match freq {
            Some(f) => match f.get(i) {
                Some(&f) => f,
                None => break,
            },
            None => 1.0,
        };
        if !(f >= 0.0 && f == libm::trunc(f) && f.is_finite()) {
            return Err("Frequencies must be whole numbers >= 0");
        }
        if !v.is_finite() {
            return Err("Data must be finite numbers");
        }
        if f > 0.0 {
            pts.push((v, f));
        }
    }
    if pts.is_empty() {
        return Err("No data");
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n: f64 = pts.iter().map(|p| p.1).sum();
    let sum: f64 = pts.iter().map(|p| p.0 * p.1).sum();
    let sum2: f64 = pts.iter().map(|p| p.0 * p.0 * p.1).sum();
    let mean = sum / n;
    // Two passes: Σ(x − mean)² loses less than Σx² − n·mean².
    let ss: f64 = pts.iter().map(|p| (p.0 - mean) * (p.0 - mean) * p.1).sum();
    let var_p = ss / n;
    let var_s = if n > 1.0 { ss / (n - 1.0) } else { f64::NAN };

    // The k-th value of the sorted data (0-based), counting frequencies.
    let kth = |k: f64| {
        let mut seen = 0.0;
        for &(v, f) in &pts {
            seen += f;
            if k < seen {
                return v;
            }
        }
        pts[pts.len() - 1].0
    };
    // Median of the `len` values starting at position `start`.
    let median_of = |start: f64, len: f64| {
        let half = libm::floor(len / 2.0);
        if len % 2.0 == 1.0 {
            kth(start + half)
        } else {
            (kth(start + half - 1.0) + kth(start + half)) / 2.0
        }
    };
    let median = median_of(0.0, n);
    let half = libm::floor(n / 2.0);
    let (q1, q3) = if half == 0.0 { (median, median) } else { (median_of(0.0, half), median_of(n - half, half)) };
    Ok(OneVar {
        n,
        min: pts[0].0,
        q1,
        median,
        q3,
        max: pts[pts.len() - 1].0,
        sum,
        sum2,
        mean,
        s: libm::sqrt(var_s),
        sigma: libm::sqrt(var_p),
        var_s,
        var_p,
    })
}

/// A two-variable summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoVar {
    pub n: f64,
    pub mean_x: f64,
    pub mean_y: f64,
    pub sum_x: f64,
    pub sum_y: f64,
    pub sum_x2: f64,
    pub sum_y2: f64,
    pub sum_xy: f64,
    /// Sample standard deviations.
    pub sx: f64,
    pub sy: f64,
    /// Sample (n − 1) and population (n) covariances.
    pub cov_s: f64,
    pub cov_p: f64,
    /// Pearson's correlation coefficient of x and y.
    pub r: f64,
}

/// The pairs (x[i], y[i]) up to the shorter column.
pub fn pairs(x: &[f64], y: &[f64]) -> Vec<(f64, f64)> {
    x.iter().zip(y).map(|(&a, &b)| (a, b)).collect()
}

pub fn two_var(p: &[(f64, f64)]) -> Result<TwoVar, &'static str> {
    if p.is_empty() {
        return Err("No data");
    }
    if p.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return Err("Data must be finite numbers");
    }
    let n = p.len() as f64;
    let sum_x: f64 = p.iter().map(|q| q.0).sum();
    let sum_y: f64 = p.iter().map(|q| q.1).sum();
    let (mx, my) = (sum_x / n, sum_y / n);
    let sxx: f64 = p.iter().map(|q| (q.0 - mx) * (q.0 - mx)).sum();
    let syy: f64 = p.iter().map(|q| (q.1 - my) * (q.1 - my)).sum();
    let sxy: f64 = p.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum();
    let nm1 = if n > 1.0 { n - 1.0 } else { f64::NAN };
    Ok(TwoVar {
        n,
        mean_x: mx,
        mean_y: my,
        sum_x,
        sum_y,
        sum_x2: p.iter().map(|q| q.0 * q.0).sum(),
        sum_y2: p.iter().map(|q| q.1 * q.1).sum(),
        sum_xy: p.iter().map(|q| q.0 * q.1).sum(),
        sx: libm::sqrt(sxx / nm1),
        sy: libm::sqrt(syy / nm1),
        cov_s: sxy / nm1,
        cov_p: sxy / n,
        r: sxy / libm::sqrt(sxx * syy),
    })
}

/// The fit types of HP's Statistics 2Var app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Linear,
    Logarithmic,
    Exponential,
    Power,
    Exponent,
    Inverse,
    Quadratic,
    Cubic,
}

impl Fit {
    pub const ALL: [Fit; 8] = [
        Fit::Linear,
        Fit::Logarithmic,
        Fit::Exponential,
        Fit::Power,
        Fit::Exponent,
        Fit::Inverse,
        Fit::Quadratic,
        Fit::Cubic,
    ];
    pub const NAMES: [&'static str; 8] =
        ["Linear", "Logarithmic", "Exponential", "Power", "Exponent", "Inverse", "Quadratic", "Cubic"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self.index()]
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&f| f == self).unwrap_or(0)
    }

    /// The model's form, before its coefficients are known.
    pub fn form(self) -> &'static str {
        match self {
            Fit::Linear => "y = m·x + b",
            Fit::Logarithmic => "y = m·ln(x) + b",
            Fit::Exponential => "y = b·e^(m·x)",
            Fit::Power => "y = b·x^m",
            Fit::Exponent => "y = b·m^x",
            Fit::Inverse => "y = m/x + b",
            Fit::Quadratic => "y = a·x² + b·x + c",
            Fit::Cubic => "y = a·x^3 + b·x² + c·x + d",
        }
    }
}

/// A fitted model.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub fit: Fit,
    /// Linear-like fits: [m, b]. Polynomials: the coefficients from the highest power down.
    pub coef: Vec<f64>,
    /// Coefficient of determination (see the module notes).
    pub r2: f64,
}

/// Least-squares line through `p`: (slope, intercept, r).
fn line(p: &[(f64, f64)]) -> Result<(f64, f64, f64), &'static str> {
    let n = p.len() as f64;
    if p.len() < 2 {
        return Err("Fit needs 2 points or more");
    }
    let mx = p.iter().map(|q| q.0).sum::<f64>() / n;
    let my = p.iter().map(|q| q.1).sum::<f64>() / n;
    let sxx: f64 = p.iter().map(|q| (q.0 - mx) * (q.0 - mx)).sum();
    let syy: f64 = p.iter().map(|q| (q.1 - my) * (q.1 - my)).sum();
    let sxy: f64 = p.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum();
    if sxx == 0.0 {
        return Err("Fit needs different x values");
    }
    let m = sxy / sxx;
    let r = if syy == 0.0 { 1.0 } else { sxy / libm::sqrt(sxx * syy) };
    Ok((m, my - m * mx, r))
}

/// Solve the square system `a`·x = `b` by Gaussian elimination with partial pivoting.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| libm::fabs(a[i][c]).total_cmp(&libm::fabs(a[j][c])))?;
        if libm::fabs(a[p][c]) < 1e-300 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        let (pivot_rows, rest) = a.split_at_mut(c + 1);
        let pivot = &pivot_rows[c];
        for (k, row) in rest.iter_mut().enumerate() {
            let f = row[c] / pivot[c];
            for (x, p) in row[c..].iter_mut().zip(&pivot[c..]) {
                *x -= f * p;
            }
            b[c + 1 + k] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|j| a[r][j] * x[j]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    Some(x)
}

/// Least-squares polynomial of `degree`; coefficients from the highest power down.
fn poly(p: &[(f64, f64)], degree: usize) -> Result<Vec<f64>, &'static str> {
    let k = degree + 1;
    let mut xs: Vec<f64> = p.iter().map(|q| q.0).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    if xs.len() < k {
        return Err(if degree == 2 { "Quadratic fit needs 3 different x" } else { "Cubic fit needs 4 different x" });
    }
    // Normal equations: Σ x^(i+j) · c_j = Σ x^i · y, with c_j the coefficient of x^j.
    let mut a = vec![vec![0.0; k]; k];
    let mut b = vec![0.0; k];
    for &(x, y) in p {
        let pw: Vec<f64> = (0..2 * k).map(|e| libm::pow(x, e as f64)).collect();
        for i in 0..k {
            for j in 0..k {
                a[i][j] += pw[i + j];
            }
            b[i] += pw[i] * y;
        }
    }
    let mut c = solve(a, b).ok_or("Fit has no unique solution")?;
    c.reverse();
    Ok(c)
}

/// Fit `fit` to the pairs `p`.
pub fn fit(fit: Fit, p: &[(f64, f64)]) -> Result<Model, &'static str> {
    let ln_x = |p: &[(f64, f64)], why| -> Result<Vec<(f64, f64)>, &'static str> {
        p.iter().map(|&(x, y)| if x > 0.0 { Ok((libm::log(x), y)) } else { Err(why) }).collect()
    };
    let ln_y = |p: &[(f64, f64)], why| -> Result<Vec<(f64, f64)>, &'static str> {
        p.iter().map(|&(x, y)| if y > 0.0 { Ok((x, libm::log(y))) } else { Err(why) }).collect()
    };
    let (coef, r2) = match fit {
        Fit::Linear => {
            let (m, b, r) = line(p)?;
            (vec![m, b], r * r)
        }
        Fit::Logarithmic => {
            let (m, b, r) = line(&ln_x(p, "Logarithmic fit needs x > 0")?)?;
            (vec![m, b], r * r)
        }
        Fit::Exponential => {
            let (m, lb, r) = line(&ln_y(p, "Exponential fit needs y > 0")?)?;
            (vec![m, libm::exp(lb)], r * r)
        }
        Fit::Power => {
            let q = ln_x(p, "Power fit needs x > 0")?;
            let (m, lb, r) = line(&ln_y(&q, "Power fit needs y > 0")?)?;
            (vec![m, libm::exp(lb)], r * r)
        }
        Fit::Exponent => {
            let (lm, lb, r) = line(&ln_y(p, "Exponent fit needs y > 0")?)?;
            (vec![libm::exp(lm), libm::exp(lb)], r * r)
        }
        Fit::Inverse => {
            let q: Result<Vec<(f64, f64)>, _> = p
                .iter()
                .map(|&(x, y)| if x != 0.0 { Ok((1.0 / x, y)) } else { Err("Inverse fit needs x <> 0") })
                .collect();
            let (m, b, r) = line(&q?)?;
            (vec![m, b], r * r)
        }
        Fit::Quadratic | Fit::Cubic => {
            let c = poly(p, if fit == Fit::Quadratic { 2 } else { 3 })?;
            let model = Model { fit, coef: c.clone(), r2: 0.0 };
            let my = p.iter().map(|q| q.1).sum::<f64>() / p.len() as f64;
            let ss_tot: f64 = p.iter().map(|q| (q.1 - my) * (q.1 - my)).sum();
            let ss_res: f64 = p.iter().map(|q| (q.1 - model.eval(q.0)) * (q.1 - model.eval(q.0))).sum();
            (c, if ss_tot == 0.0 { 1.0 } else { 1.0 - ss_res / ss_tot })
        }
    };
    Ok(Model { fit, coef, r2 })
}

impl Model {
    /// The fitted y at `x` (NaN where the model is undefined).
    pub fn eval(&self, x: f64) -> f64 {
        let c = &self.coef;
        match self.fit {
            Fit::Linear => c[0] * x + c[1],
            Fit::Logarithmic => c[0] * libm::log(x) + c[1],
            Fit::Exponential => c[1] * libm::exp(c[0] * x),
            Fit::Power => c[1] * libm::pow(x, c[0]),
            Fit::Exponent => c[1] * libm::pow(c[0], x),
            Fit::Inverse => c[0] / x + c[1],
            Fit::Quadratic | Fit::Cubic => c.iter().fold(0.0, |acc, &k| acc * x + k),
        }
    }

    /// The equation with its coefficients, numbers written by `num`: "y = 2·x + 1".
    pub fn equation(&self, num: impl Fn(f64) -> String) -> String {
        let c = &self.coef;
        let terms: Vec<(f64, String)> = match self.fit {
            Fit::Linear => vec![(c[0], "·x".into()), (c[1], String::new())],
            Fit::Logarithmic => vec![(c[0], "·ln(x)".into()), (c[1], String::new())],
            Fit::Exponential => return format!("y = {}·e^({}·x)", num(c[1]), num(c[0])),
            Fit::Power => return format!("y = {}·x^{}", num(c[1]), num(c[0])),
            Fit::Exponent => return format!("y = {}·{}^x", num(c[1]), num(c[0])),
            Fit::Inverse => vec![(c[0], "/x".into()), (c[1], String::new())],
            Fit::Quadratic | Fit::Cubic => {
                let d = c.len() - 1;
                c.iter()
                    .enumerate()
                    .map(|(i, &k)| {
                        let pw = match d - i {
                            0 => String::new(),
                            1 => "·x".into(),
                            2 => "·x²".into(),
                            e => format!("·x^{e}"),
                        };
                        (k, pw)
                    })
                    .collect()
            }
        };
        let mut s = String::from("y =");
        for (i, (k, suffix)) in terms.iter().enumerate() {
            let neg = *k < 0.0 || (*k == 0.0 && k.is_sign_negative());
            let mag = num(libm::fabs(*k));
            match (i, neg) {
                (0, true) => s += &format!(" -{mag}{suffix}"),
                (0, false) => s += &format!(" {mag}{suffix}"),
                (_, true) => s += &format!(" - {mag}{suffix}"),
                (_, false) => s += &format!(" + {mag}{suffix}"),
            }
        }
        s
    }
}

/// Counts of `x` (with frequencies) in bins [start + k·width, start + (k+1)·width), k = 0..: the
/// bins up to the one holding the largest value. Values below `start` are left out.
pub fn histogram(x: &[f64], freq: Option<&[f64]>, start: f64, width: f64) -> Vec<f64> {
    let mut bins: Vec<f64> = Vec::new();
    if !(width > 0.0 && width.is_finite() && start.is_finite()) {
        return bins;
    }
    for (i, &v) in x.iter().enumerate() {
        let f = match freq {
            Some(f) => match f.get(i) {
                Some(&f) => f,
                None => break,
            },
            None => 1.0,
        };
        if v < start || !v.is_finite() || f.is_nan() || f <= 0.0 {
            continue;
        }
        let k = libm::floor((v - start) / width) as usize;
        if k > 10_000 {
            continue;
        }
        if bins.len() <= k {
            bins.resize(k + 1, 0.0);
        }
        bins[k] += f;
    }
    bins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        libm::fabs(a - b) <= 1e-9 * (1.0 + libm::fabs(b))
    }

    #[test]
    fn quartiles_leave_the_median_out_of_both_halves() {
        let odd = one_var(&[7.0, 1.0, 3.0, 5.0, 2.0, 6.0, 4.0], None).unwrap();
        assert_eq!((odd.min, odd.q1, odd.median, odd.q3, odd.max), (1.0, 2.0, 4.0, 6.0, 7.0));
        let even = one_var(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], None).unwrap();
        assert_eq!((even.q1, even.median, even.q3), (2.5, 4.5, 6.5));
        let one = one_var(&[3.0], None).unwrap();
        assert_eq!((one.q1, one.median, one.q3), (3.0, 3.0, 3.0));
        assert!(one.s.is_nan() && one.sigma == 0.0);
        let two = one_var(&[1.0, 3.0], None).unwrap();
        assert_eq!((two.q1, two.median, two.q3), (1.0, 2.0, 3.0));
    }

    #[test]
    fn summary_of_a_textbook_sample() {
        // 2 4 4 4 5 5 7 9: mean 5, population σ = 2, sample s = sqrt(32/7).
        let v = one_var(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0], None).unwrap();
        assert_eq!((v.n, v.sum, v.sum2, v.mean), (8.0, 40.0, 232.0, 5.0));
        assert!(close(v.sigma, 2.0) && close(v.var_p, 4.0));
        assert!(close(v.var_s, 32.0 / 7.0) && close(v.s, libm::sqrt(32.0 / 7.0)));
        assert_eq!((v.q1, v.median, v.q3), (4.0, 4.5, 6.0));
    }

    #[test]
    fn frequencies_count_values_again() {
        let f = one_var(&[2.0, 4.0, 5.0, 7.0, 9.0], Some(&[1.0, 3.0, 2.0, 1.0, 1.0])).unwrap();
        let plain = one_var(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0], None).unwrap();
        assert_eq!(f, plain);
        // A zero frequency drops the value; a short frequency column ends the data.
        let z = one_var(&[1.0, 100.0, 3.0], Some(&[1.0, 0.0])).unwrap();
        assert_eq!((z.n, z.max), (1.0, 1.0));
        assert!(one_var(&[1.0], Some(&[0.5])).is_err());
        assert!(one_var(&[1.0], Some(&[-1.0])).is_err());
        assert!(one_var(&[], None).is_err());
    }

    #[test]
    fn two_var_summary_and_linear_fit() {
        // y = 2x + 1 with noise: hand-worked sums.
        let p = pairs(&[1.0, 2.0, 3.0, 4.0, 5.0], &[3.0, 5.0, 7.0, 9.0, 12.0]);
        let s = two_var(&p).unwrap();
        assert_eq!((s.n, s.sum_x, s.sum_y, s.sum_x2, s.sum_y2, s.sum_xy), (5.0, 15.0, 36.0, 55.0, 308.0, 130.0));
        assert_eq!((s.mean_x, s.mean_y), (3.0, 7.2));
        // Sxy = 130 − 15·36/5 = 22, Sxx = 10, Syy = 308 − 259.2 = 48.8.
        assert!(close(s.cov_s, 22.0 / 4.0) && close(s.cov_p, 22.0 / 5.0));
        assert!(close(s.r, 22.0 / libm::sqrt(10.0 * 48.8)));
        let m = fit(Fit::Linear, &p).unwrap();
        assert!(close(m.coef[0], 2.2) && close(m.coef[1], 0.6));
        assert!(close(m.r2, s.r * s.r));
        assert!(close(m.eval(10.0), 22.6));
        assert_eq!(m.equation(|v| format!("{}", libm::round(v * 1e6) / 1e6)), "y = 2.2·x + 0.6");
    }

    #[test]
    fn transformed_fits_find_exact_curves() {
        let xs = [1.0, 2.0, 3.0, 4.0, 5.0];
        let make = |f: &dyn Fn(f64) -> f64| -> Vec<(f64, f64)> { xs.iter().map(|&x| (x, f(x))).collect() };
        let e = fit(Fit::Exponential, &make(&|x| 3.0 * libm::exp(0.5 * x))).unwrap();
        assert!(close(e.coef[0], 0.5) && close(e.coef[1], 3.0) && close(e.r2, 1.0));
        let pw = fit(Fit::Power, &make(&|x| 2.0 * libm::pow(x, 1.5))).unwrap();
        assert!(close(pw.coef[0], 1.5) && close(pw.coef[1], 2.0));
        let ex = fit(Fit::Exponent, &make(&|x| 4.0 * libm::pow(2.0, x))).unwrap();
        assert!(close(ex.coef[0], 2.0) && close(ex.coef[1], 4.0));
        let lg = fit(Fit::Logarithmic, &make(&|x| 2.0 * libm::log(x) - 1.0)).unwrap();
        assert!(close(lg.coef[0], 2.0) && close(lg.coef[1], -1.0));
        let inv = fit(Fit::Inverse, &make(&|x| 6.0 / x + 1.0)).unwrap();
        assert!(close(inv.coef[0], 6.0) && close(inv.coef[1], 1.0));
        assert!(fit(Fit::Logarithmic, &[(0.0, 1.0), (1.0, 2.0)]).is_err());
        assert!(fit(Fit::Exponential, &[(1.0, -1.0), (2.0, 2.0)]).is_err());
        assert!(fit(Fit::Linear, &[(1.0, 1.0)]).is_err());
        assert!(fit(Fit::Linear, &[(1.0, 1.0), (1.0, 2.0)]).is_err());
    }

    #[test]
    fn polynomial_fits() {
        let p: Vec<(f64, f64)> = (-3..=3).map(|x| x as f64).map(|x| (x, 2.0 * x * x - 3.0 * x + 1.0)).collect();
        let q = fit(Fit::Quadratic, &p).unwrap();
        assert!(close(q.coef[0], 2.0) && close(q.coef[1], -3.0) && close(q.coef[2], 1.0), "{:?}", q.coef);
        assert!(close(q.r2, 1.0));
        assert_eq!(q.equation(|v| format!("{v}")), "y = 2·x² - 3·x + 1");
        let c: Vec<(f64, f64)> = (0..6).map(|x| x as f64).map(|x| (x, x * x * x - x)).collect();
        let cu = fit(Fit::Cubic, &c).unwrap();
        assert!(libm::fabs(cu.coef[0] - 1.0) < 1e-9 && libm::fabs(cu.coef[2] + 1.0) < 1e-9, "{:?}", cu.coef);
        assert!(libm::fabs(cu.eval(10.0) - 990.0) < 1e-6);
        // Four points on (x − 1)²: least squares finds it exactly.
        let ls = fit(Fit::Quadratic, &[(0.0, 1.0), (1.0, 0.0), (2.0, 1.0), (3.0, 4.0)]).unwrap();
        assert!(close(ls.coef[0], 1.0) && close(ls.coef[1], -2.0) && close(ls.coef[2], 1.0));
        assert!(fit(Fit::Cubic, &[(0.0, 1.0), (1.0, 0.0), (2.0, 1.0)]).is_err());
    }

    #[test]
    fn a_parabola_through_noisy_points() {
        // (−1,2) (0,0) (1,1) (2,6): Σx=2 Σx²=6 Σx³=8 Σx⁴=18 Σy=9 Σxy=11 Σx²y=27.
        // Normal equations [4 2 6; 2 6 8; 6 8 18]·[c b a] = [9 11 27] ⇒ a = 1.75, b = −0.45, c = −0.15.
        let q = fit(Fit::Quadratic, &[(-1.0, 2.0), (0.0, 0.0), (1.0, 1.0), (2.0, 6.0)]).unwrap();
        assert!(close(q.coef[0], 1.75) && close(q.coef[1], -0.45) && close(q.coef[2], -0.15), "{:?}", q.coef);
        assert!(q.r2 > 0.9 && q.r2 < 1.0);
    }

    #[test]
    fn histogram_bins() {
        let h = histogram(&[0.0, 0.5, 1.0, 2.9, 3.0, -1.0], None, 0.0, 1.0);
        assert_eq!(h, [2.0, 1.0, 1.0, 1.0]);
        let f = histogram(&[1.0, 2.0], Some(&[3.0, 2.0]), 0.0, 2.0);
        assert_eq!(f, [3.0, 2.0]);
        assert!(histogram(&[1.0], None, 0.0, 0.0).is_empty());
    }
}
