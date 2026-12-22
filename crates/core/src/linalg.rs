// SPDX-License-Identifier: GPL-3.0-or-later
//! Singular value decomposition for the solver's small matrices.
use crate::Real;
use crate::problem::MAX_UNKNOWNS;

/// Most rows: one per observation and one per prior.
pub(crate) const MAX_ROWS: usize = crate::problem::MAX_OBSERVATIONS + MAX_UNKNOWNS;

pub(crate) type Matrix<R> = [[R; MAX_UNKNOWNS]; MAX_ROWS];
pub(crate) type Square<R> = [[R; MAX_UNKNOWNS]; MAX_UNKNOWNS];

/// One-sided Jacobi SVD of the top-left `rows` × `cols` of `a`.
///
/// On return the columns of `a` are mutually orthogonal, and equal to U·Σ;
/// `v` holds V, and `s` the singular values (column lengths), in no
/// particular order. Working on `a` directly, rather than on AᵀA, keeps the
/// small singular values accurate, which matters in `f32`.
pub(crate) fn svd<R: Real>(
    a: &mut Matrix<R>,
    rows: usize,
    cols: usize,
    v: &mut Square<R>,
    s: &mut [R; MAX_UNKNOWNS],
) {
    let zero = R::zero();
    let one = R::from_f64(1.0);
    let eps = R::from_f64(R::EPSILON);
    for (i, row) in v.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            *x = if i == j { one } else { zero };
        }
    }
    // Convergence is quadratic; a handful of sweeps is normal.
    for _ in 0..40 {
        let mut rotated = false;
        for p in 0..cols {
            for q in p + 1..cols {
                let (mut alpha, mut beta, mut gamma) = (zero, zero, zero);
                for row in a.iter().take(rows) {
                    alpha = alpha + row[p] * row[p];
                    beta = beta + row[q] * row[q];
                    gamma = gamma + row[p] * row[q];
                }
                if gamma.abs() <= eps * (alpha * beta).sqrt() || gamma == zero {
                    continue;
                }
                rotated = true;
                let zeta = (beta - alpha) / (R::from_f64(2.0) * gamma);
                let t = one / (zeta.abs() + (one + zeta * zeta).sqrt());
                let t = if zeta < zero { -t } else { t };
                let c = one / (one + t * t).sqrt();
                let sn = c * t;
                for row in a.iter_mut().take(rows).chain(v.iter_mut().take(cols)) {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c * x - sn * y;
                    row[q] = sn * x + c * y;
                }
            }
        }
        if !rotated {
            break;
        }
    }
    for (j, sj) in s.iter_mut().enumerate().take(cols) {
        let mut sum = zero;
        for row in a.iter().take(rows) {
            sum = sum + row[j] * row[j];
        }
        *sj = sum.sqrt();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconstructs_matrix() {
        let original = [
            [2.0, 1.0, 0.5],
            [1.0, 3.0, -1.0],
            [0.0, 1.0, 1.0],
            [4.0, -2.0, 0.0],
        ];
        let mut a: Matrix<f64> = [[0.0; MAX_UNKNOWNS]; MAX_ROWS];
        for (i, r) in original.iter().enumerate() {
            a[i][..3].copy_from_slice(r);
        }
        let mut v = [[0.0; MAX_UNKNOWNS]; MAX_UNKNOWNS];
        let mut s = [0.0; MAX_UNKNOWNS];
        svd(&mut a, 4, 3, &mut v, &mut s);
        // A = (UΣ) Vᵀ, and UΣ is what is left in `a`.
        for (i, r) in original.iter().enumerate() {
            for (j, &x) in r.iter().enumerate() {
                let y: f64 = (0..3).map(|k| a[i][k] * v[j][k]).sum();
                assert!((x - y).abs() < 1e-12);
            }
        }
        // Singular values of a rank-deficient matrix.
        let mut a: Matrix<f64> = [[0.0; MAX_UNKNOWNS]; MAX_ROWS];
        a[0][..2].copy_from_slice(&[1.0, 2.0]);
        a[1][..2].copy_from_slice(&[2.0, 4.0]);
        svd(&mut a, 2, 2, &mut v, &mut s);
        let (lo, hi) = (s[0].min(s[1]), s[0].max(s[1]));
        assert!(lo < 1e-12 && (hi - 5.0).abs() < 1e-12);
    }
}
