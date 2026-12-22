//! Linear systems A·x = b by Gaussian elimination with partial pivoting, as HP's Linear Solver
//! shows them: one solution, none, or infinitely many.

use alloc::vec::Vec;

/// What a linear system has.
#[derive(Clone, Debug, PartialEq)]
pub enum Solution {
    One(Vec<f64>),
    /// Contradictory equations (0 = 1 after elimination).
    None,
    /// Fewer independent equations than unknowns, and no contradiction.
    Infinite,
}

/// Solve the system given as its augmented rows `[a_i1 .. a_in | b_i]` (n rows of n + 1).
pub fn solve(mut m: Vec<Vec<f64>>) -> Solution {
    let n = m.len();
    if n == 0 || m.iter().any(|r| r.len() != n + 1 || r.iter().any(|v| !v.is_finite())) {
        return Solution::None;
    }
    // What counts as zero, relative to the size of the coefficients.
    let big = m.iter().flat_map(|r| r[..n].iter()).fold(0.0f64, |a, v| a.max(libm::fabs(*v)));
    let eps = 1e-12 * big.max(f64::MIN_POSITIVE);
    let mut row = 0;
    let mut pivots = Vec::new();
    for col in 0..n {
        let Some(p) = (row..n).max_by(|&i, &j| libm::fabs(m[i][col]).total_cmp(&libm::fabs(m[j][col]))) else {
            break;
        };
        if libm::fabs(m[p][col]) <= eps {
            continue;
        }
        m.swap(row, p);
        let pivot = m[row].clone();
        for (i, r) in m.iter_mut().enumerate() {
            let k = r[col] / pivot[col];
            if i != row && k != 0.0 {
                for (a, b) in r[col..].iter_mut().zip(&pivot[col..]) {
                    *a -= k * b;
                }
            }
        }
        pivots.push(col);
        row += 1;
    }
    if row < n {
        let bsize = m.iter().fold(big, |a, r| a.max(libm::fabs(r[n])));
        let contradiction = m[row..].iter().any(|r| libm::fabs(r[n]) > 1e-10 * bsize.max(1.0));
        return if contradiction { Solution::None } else { Solution::Infinite };
    }
    let x = pivots
        .iter()
        .enumerate()
        .map(|(r, &c)| {
            let v = m[r][n] / m[r][c];
            // -0 shows as 0.
            if v == 0.0 {
                0.0
            } else {
                v
            }
        })
        .collect();
    Solution::One(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(m: &[&[f64]]) -> Vec<f64> {
        match solve(m.iter().map(|r| r.to_vec()).collect()) {
            Solution::One(x) => x,
            s => panic!("expected one solution, got {s:?}"),
        }
    }

    fn close(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| libm::fabs(x - y) < 1e-10 * y.abs().max(1.0))
    }

    #[test]
    fn two_and_three_unknowns() {
        // x + y = 3, x − y = 1.
        assert!(close(&one(&[&[1.0, 1.0, 3.0], &[1.0, -1.0, 1.0]]), &[2.0, 1.0]));
        // HP's example: 6x + 9y + 6z = 5, 7x + 10y + 8z = 10, 6x + 4y = 6.
        let x = one(&[&[6.0, 9.0, 6.0, 5.0], &[7.0, 10.0, 8.0, 10.0], &[6.0, 4.0, 0.0, 6.0]]);
        let back =
            [6.0 * x[0] + 9.0 * x[1] + 6.0 * x[2], 7.0 * x[0] + 10.0 * x[1] + 8.0 * x[2], 6.0 * x[0] + 4.0 * x[1]];
        assert!(close(&back, &[5.0, 10.0, 6.0]), "{x:?}");
    }

    #[test]
    fn needs_pivoting() {
        // A zero on the diagonal, and a tiny pivot that naive elimination ruins.
        assert!(close(&one(&[&[0.0, 1.0, 2.0], &[1.0, 0.0, 3.0]]), &[3.0, 2.0]));
        assert!(close(&one(&[&[1e-20, 1.0, 1.0], &[1.0, 1.0, 2.0]]), &[1.0, 1.0]));
    }

    #[test]
    fn none_and_infinitely_many() {
        let m = |rows: &[&[f64]]| rows.iter().map(|r| r.to_vec()).collect::<Vec<_>>();
        assert_eq!(solve(m(&[&[1.0, 1.0, 1.0], &[2.0, 2.0, 3.0]])), Solution::None);
        assert_eq!(solve(m(&[&[1.0, 1.0, 1.0], &[2.0, 2.0, 2.0]])), Solution::Infinite);
        assert_eq!(solve(m(&[&[0.0, 0.0, 0.0], &[0.0, 0.0, 0.0]])), Solution::Infinite, "all zero");
        assert_eq!(solve(m(&[&[0.0, 0.0, 1.0], &[0.0, 0.0, 0.0]])), Solution::None);
        // Rank 2 of 3, consistent and not.
        let a = m(&[&[1.0, 2.0, 3.0, 6.0], &[2.0, 4.0, 6.0, 12.0], &[1.0, 0.0, 1.0, 2.0]]);
        assert_eq!(solve(a), Solution::Infinite);
        let a = m(&[&[1.0, 2.0, 3.0, 6.0], &[2.0, 4.0, 6.0, 13.0], &[1.0, 0.0, 1.0, 2.0]]);
        assert_eq!(solve(a), Solution::None);
        // Nearly singular from rounding (0.1 + 0.2 ≠ 0.3) still counts as singular.
        let a = m(&[&[0.1, 0.2, 0.3], &[0.3, 0.6000000000000001, 0.9]]);
        assert_eq!(solve(a), Solution::Infinite);
    }

    #[test]
    fn six_unknowns() {
        // A diagonally dominant 6×6 with a known answer.
        let want = [1.0, -2.0, 3.0, 0.5, -1.5, 4.0];
        let mut rows = Vec::new();
        for i in 0..6 {
            let mut r: Vec<f64> = (0..6).map(|j| if i == j { 10.0 } else { (i + 2 * j) as f64 % 3.0 }).collect();
            let b = r.iter().zip(&want).map(|(a, x)| a * x).sum();
            r.push(b);
            rows.push(r);
        }
        let Solution::One(x) = solve(rows) else { panic!() };
        assert!(close(&x, &want), "{x:?}");
    }
}
