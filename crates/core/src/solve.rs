// SPDX-License-Identifier: GPL-3.0-or-later
//! The constraint solver: weighted least squares by Levenberg-Marquardt, with
//! derivatives by automatic differentiation and a singular value
//! decomposition to tell what the data does and does not determine.
use crate::linalg::{MAX_ROWS, Matrix, Square, svd};
use crate::problem::{Arc, MAX_OBSERVATIONS, MAX_UNKNOWNS, Storage, Values, lift_event, measure};
use crate::{
    Direction, Dual, Error, Event, Extent, Measure, Observation, Problem, Quantity, Real, Shot,
};

/// A fitted constraint more than this many σ from its observed or prior value
/// makes a problem [inconsistent](Status::Inconsistent).
pub const INCONSISTENT_SIGMAS: f64 = 5.0;

/// When the search runs out of steps with a constraint still missing by more
/// than this many times [`INCONSISTENT_SIGMAS`], and the last step gained
/// less than [`STALLED`] of the cost, the data contradicts itself: the fit
/// is reported as inconsistent rather than unsettled.
const HOPELESS: f64 = 100.0;

/// A step that lowers the cost by less than this fraction has stalled.
const STALLED: f64 = 0.01;

/// An unknown takes part in a direction when its share of it is above this.
const PART: f64 = 0.1;

/// Most trajectory calculations in one solve.
const MAX_EVALUATIONS: u32 = 100;

/// How well the data pins down the unknowns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// As many independent constraints as unknowns; they fit exactly.
    Determined,
    /// More constraints than unknowns; the solution is a weighted least-squares
    /// fit, and every constraint fits within [`INCONSISTENT_SIGMAS`].
    Overdetermined,
    /// Solved, but at least one unknown is too uncertain to rely on: see
    /// [`Estimate::weak`].
    WeaklyDetermined,
    /// Some combination of unknowns is not fixed by the data: see
    /// [`Estimate::free`]. That includes a combination the data fixes so
    /// loosely that some unknown's 1σ along it is wider than its whole valid
    /// range. The values are one solution among many, the one nearest the
    /// starting point.
    Underdetermined,
    /// The best fit found from the starting point misses a constraint by more
    /// than [`INCONSISTENT_SIGMAS`]: see [`Solution::residuals`]. The data may
    /// contradict itself, or another starting point may lead to a better fit.
    ///
    /// [`Problem::solve`] gives this only with more constraints than unknowns.
    /// With fewer, a misfit is a dead end and it fails with
    /// [`Error::Unreachable`]; then [`Problem::closest`] gives this status.
    Inconsistent,
}

/// A solved unknown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate<R> {
    /// Which quantity.
    pub quantity: Quantity,
    /// Its best value.
    pub value: R,
    /// Its 1σ uncertainty, from the uncertainties of the constraints. Infinite
    /// if it is free.
    pub sigma: R,
    /// The data leaves it free to move, together with other free unknowns.
    pub free: bool,
    /// Its uncertainty is above [`Quantity::weak_sigma`].
    pub weak: bool,
}

/// Which constraint a [`Residual`] belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constraint {
    /// An observation, by its index in [`Problem::observations`].
    Observation(usize),
    /// An unknown's prior, by the unknown's index in [`Problem::unknowns`].
    Prior(usize),
}

/// How well one constraint is met by the solution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Residual<R> {
    /// Which constraint.
    pub constraint: Constraint,
    /// Solved value minus observed value, in the constraint's own unit.
    pub misfit: R,
    /// The 1σ uncertainty used for the constraint.
    pub sigma: R,
    /// True if `sigma` is a default, not one given by the caller.
    pub default_sigma: bool,
}

impl<R: Real> Residual<R> {
    /// The misfit in units of σ.
    pub fn normalized(&self) -> R {
        self.misfit / self.sigma
    }
}

/// A predicted value with its uncertainty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prediction<R> {
    /// The value.
    pub value: R,
    /// Its 1σ uncertainty, carried through from the unknowns. Infinite if it
    /// depends on a combination the data leaves free.
    pub sigma: R,
}

/// One place where a measure passes through a value, from
/// [`Solution::crossings`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing<R> {
    /// Which way the measure was going: rising or falling.
    pub direction: Direction,
    /// The measure asked for, there.
    pub prediction: Prediction<R>,
}

/// How many crossings [`Solution::crossings`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crossings {
    /// Number written to the output.
    pub count: usize,
    /// False if there were more than the output could hold.
    pub complete: bool,
}

/// The result of [`Problem::solve`].
#[derive(Clone, Debug)]
pub struct Solution<'a, R> {
    problem: Problem<'a, R>,
    values: Values<R>,
    storage: Storage<R>,
    status: Status,
    estimates: [Estimate<R>; MAX_UNKNOWNS],
    residuals: [Residual<R>; MAX_ROWS],
    residual_count: usize,
    rank: usize,
    evaluations: u32,
    /// Singular value decomposition of the scaled Jacobian at the solution.
    v: Square<R>,
    s: [R; MAX_UNKNOWNS],
    scale: [R; MAX_UNKNOWNS],
    active: [bool; MAX_UNKNOWNS],
}

/// The result of [`Problem::analyse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Analysis {
    /// Number of unknowns.
    pub unknowns: usize,
    /// Number of constraints: observations and priors.
    pub constraints: usize,
    /// Number of independent combinations of unknowns the data determines.
    pub rank: usize,
    free: [bool; MAX_UNKNOWNS],
}

impl Analysis {
    /// Number of independent combinations the data leaves free: how many
    /// more facts are needed, at least.
    pub fn free_count(&self) -> usize {
        self.unknowns - self.rank
    }

    /// Whether unknown `i`, by its index in [`Problem::unknowns`], takes part
    /// in a free combination.
    pub fn is_free(&self, i: usize) -> bool {
        self.free[i]
    }
}

/// The starting point of a fit.
struct Start<R> {
    base: Values<R>,
    fit: Fit<R>,
    lo: [R; MAX_UNKNOWNS],
    hi: [R; MAX_UNKNOWNS],
    span: [R; MAX_UNKNOWNS],
    rows: usize,
}

/// Working state of a fit.
struct Fit<R> {
    x: [R; MAX_UNKNOWNS],
    r: [R; MAX_ROWS],
    jac: Matrix<R>,
}

impl<R: Real> Fit<R> {
    fn cost(&self, rows: usize) -> R {
        sum_squares(&self.r[..rows])
    }
}

fn sum_squares<R: Real>(r: &[R]) -> R {
    r.iter().fold(R::zero(), |sum, &x| sum + x * x)
}

/// The Jacobian with each column divided by its scale, decomposed.
struct Decomposition<R> {
    us: Matrix<R>,
    v: Square<R>,
    s: [R; MAX_UNKNOWNS],
    /// Directions the data determines. The others are free: their singular
    /// value is lost in rounding, or so small that some unknown's uncertainty
    /// along them is wider than its whole valid range.
    active: [bool; MAX_UNKNOWNS],
    largest: R,
}

impl<'a, R: Real> Problem<'a, R> {
    /// Finds the values of the unknowns that best fit the observations and
    /// priors, and says how well they are determined.
    ///
    /// Fails with [`Error::AtBound`] if the best fit lies on a bound,
    /// [`Error::Unreachable`] if the best fit is a dead end that meets no
    /// constraint, [`Error::NotReached`] if the starting point does not reach
    /// an observation, and [`Error::NoConvergence`] if the search runs out of
    /// steps. A search that runs out of steps while a constraint still misses
    /// by hundreds of σ, and barely improving, has nothing left to settle: it
    /// ends [`Status::Inconsistent`] at the best fit found, so the misfits can
    /// be seen.
    pub fn solve(&self) -> Result<Solution<'a, R>, Error> {
        self.search(false)
    }

    /// Where [`solve`](Self::solve) got to when it fails with
    /// [`Error::Unreachable`]: the best fit found from the starting point, as
    /// a solution with [`Status::Inconsistent`], so that
    /// [`Solution::residuals`] can say which constraints it misses and by how
    /// much. In every other case this is the same as `solve`.
    ///
    /// It says nothing about whether another starting point would do better.
    pub fn closest(&self) -> Result<Solution<'a, R>, Error> {
        self.search(true)
    }

    /// Solves. `dead_end` says whether a best fit that meets no constraint is
    /// a solution, with [`Status::Inconsistent`], or an error.
    fn search(&self, dead_end: bool) -> Result<Solution<'a, R>, Error> {
        let Start {
            base,
            mut fit,
            lo,
            hi,
            span,
            rows,
        } = self.start()?;
        let c = R::from_f64;
        let zero = R::zero();
        let n = self.unknowns.len();

        self.linearize(&base, &mut fit)?;
        let mut evaluations = 1;
        let mut scale = [zero; MAX_UNKNOWNS];
        update_scale(&fit.jac, rows, n, &mut scale);
        let tolerance = c(R::EPSILON.sqrt());
        let mut lambda = zero;
        let mut cost = fit.cost(rows);
        let mut trial = [zero; MAX_ROWS];
        // Set when the steps run out; `gain` is the fraction of the cost the
        // last accepted step took off.
        let mut exhausted = false;
        let mut gain = c(1.0);

        let dec = loop {
            let dec = decompose(&fit.jac, rows, n, &scale, &span);
            let step = |lambda: R| {
                let mut delta = [zero; MAX_UNKNOWNS];
                for j in 0..n {
                    let sj = dec.s[j];
                    if !dec.active[j] {
                        continue;
                    }
                    let mut p = zero;
                    for i in 0..rows {
                        p = p + dec.us[i][j] * fit.r[i];
                    }
                    let w = p / (sj * sj + lambda);
                    for (k, d) in delta.iter_mut().enumerate().take(n) {
                        *d = *d - dec.v[k][j] * w;
                    }
                }
                for (d, s) in delta.iter_mut().zip(scale) {
                    *d = *d / unit(s);
                }
                delta
            };
            let mut accepted = false;
            loop {
                let delta = step(lambda);
                let mut next = fit.x;
                for k in 0..n {
                    next[k] = (next[k] + delta[k]).max(lo[k]).min(hi[k]);
                }
                // How far the residuals are expected to move, in σ.
                let mut change = zero;
                for row in fit.jac.iter().take(rows) {
                    let mut m = zero;
                    for k in 0..n {
                        m = m + row[k] * (next[k] - fit.x[k]);
                    }
                    change = change + m * m;
                }
                if change.sqrt() <= tolerance {
                    break;
                }
                if evaluations >= MAX_EVALUATIONS {
                    exhausted = true;
                    break;
                }
                evaluations += 1;
                let better = match self.residuals_at(&base, &next, &mut trial) {
                    Ok(()) => sum_squares(&trial[..rows]) < cost,
                    Err(_) => false,
                };
                if better {
                    gain = (cost - sum_squares(&trial[..rows])) / cost;
                    if evaluations >= MAX_EVALUATIONS {
                        // No evaluation left to linearize at the new point:
                        // finish at the last one, which `dec` describes.
                        exhausted = true;
                        break;
                    }
                    fit.x = next;
                    accepted = true;
                    break;
                }
                let biggest = dec.largest * dec.largest;
                lambda = if lambda > zero {
                    lambda * c(10.0)
                } else {
                    biggest * c(1e-3)
                };
                // Nowhere downhill, even in tiny steps: this is a minimum.
                if lambda > biggest * c(1e12) || !(lambda.is_finite() && lambda > zero) {
                    break;
                }
            }
            if !accepted {
                break dec;
            }
            evaluations += 1;
            self.linearize(&base, &mut fit)?;
            update_scale(&fit.jac, rows, n, &mut scale);
            cost = fit.cost(rows);
            lambda = lambda / c(10.0);
            if lambda < dec.largest * dec.largest * c(1e-6) {
                lambda = zero;
            }
        };

        // A bound that the unconstrained step would cross is holding the fit.
        let mut free_step = [zero; MAX_UNKNOWNS];
        for j in 0..n {
            if dec.active[j] {
                let mut p = zero;
                for i in 0..rows {
                    p = p + dec.us[i][j] * fit.r[i];
                }
                for (k, d) in free_step.iter_mut().enumerate().take(n) {
                    *d = *d - dec.v[k][j] * p / (dec.s[j] * dec.s[j]);
                }
            }
        }
        for (k, u) in self.unknowns.iter().enumerate() {
            let push = free_step[k] * unit(scale[k]); // in σ, roughly
            if (fit.x[k] <= lo[k] && push < -tolerance) || (fit.x[k] >= hi[k] && push > tolerance) {
                return Err(Error::AtBound(u.quantity));
            }
        }

        let mut solution = Solution {
            problem: *self,
            values: base,
            storage: Storage::new(),
            status: Status::Determined,
            estimates: [Estimate {
                quantity: Quantity::MuzzleVelocityMps,
                value: zero,
                sigma: zero,
                free: false,
                weak: false,
            }; MAX_UNKNOWNS],
            residuals: [Residual {
                constraint: Constraint::Observation(0),
                misfit: zero,
                sigma: zero,
                default_sigma: false,
            }; MAX_ROWS],
            residual_count: rows,
            rank: 0,
            evaluations,
            v: dec.v,
            s: dec.s,
            scale,
            active: dec.active,
        };
        for (k, u) in self.unknowns.iter().enumerate() {
            solution.values[u.quantity.index()] = fit.x[k];
        }
        self.fill(&solution.values, &mut solution.storage)?;

        let (rank, free) = freedom(&dec, n);
        solution.rank = rank;
        let mut any_weak = false;
        for (k, u) in self.unknowns.iter().enumerate() {
            let value = fit.x[k];
            let sigma = if free[k] {
                c(f64::INFINITY)
            } else {
                solution.covariance(k, k).sqrt()
            };
            let weak = !free[k] && sigma > u.quantity.weak_sigma(value);
            any_weak |= weak;
            solution.estimates[k] = Estimate {
                quantity: u.quantity,
                value,
                sigma,
                free: free[k],
                weak,
            };
        }

        let mut i = 0;
        for (index, o) in self.observations.iter().enumerate() {
            let sigma = o.sigma();
            solution.residuals[i] = Residual {
                constraint: Constraint::Observation(index),
                misfit: fit.r[i] * sigma,
                sigma,
                default_sigma: o.sigma.is_none(),
            };
            i += 1;
        }
        for (index, u) in self.unknowns.iter().enumerate() {
            if let Some((_, sigma)) = u.prior {
                solution.residuals[i] = Residual {
                    constraint: Constraint::Prior(index),
                    misfit: fit.r[i] * sigma,
                    sigma,
                    default_sigma: false,
                };
                i += 1;
            }
        }
        let inconsistent = solution
            .worst()
            .is_some_and(|w| w.normalized().abs() > c(INCONSISTENT_SIGMAS));

        if exhausted {
            let hopeless = solution
                .worst()
                .is_some_and(|w| w.normalized().abs() > c(HOPELESS * INCONSISTENT_SIGMAS));
            if !(inconsistent && hopeless && gain < c(STALLED)) {
                return Err(Error::NoConvergence);
            }
        }

        solution.status = if inconsistent {
            // With no more constraints than unknowns, consistent data always
            // fits exactly: missing is a dead end, not a contradiction.
            if rows <= n && !dead_end {
                return Err(Error::Unreachable);
            }
            Status::Inconsistent
        } else if solution.rank < n {
            Status::Underdetermined
        } else if any_weak {
            Status::WeaklyDetermined
        } else if rows == n {
            Status::Determined
        } else {
            Status::Overdetermined
        };
        Ok(solution)
    }

    /// Checks the problem and sets up the starting point.
    fn start(&self) -> Result<Start<R>, Error> {
        self.validate()?;
        let c = R::from_f64;
        let zero = R::zero();
        let rows =
            self.observations.len() + self.unknowns.iter().filter(|u| u.prior.is_some()).count();
        let base = self.values();

        let (mut lo, mut hi) = ([zero; MAX_UNKNOWNS], [zero; MAX_UNKNOWNS]);
        let mut fit = Fit {
            x: [zero; MAX_UNKNOWNS],
            r: [zero; MAX_ROWS],
            jac: [[zero; MAX_UNKNOWNS]; MAX_ROWS],
        };
        let mut high_arc = None;
        for (k, u) in self.unknowns.iter().enumerate() {
            let q = u.quantity;
            let (a, b) = q.valid_range();
            lo[k] = u.lower.map_or(c(a), |l| l.max(c(a)));
            hi[k] = u.upper.map_or(c(b), |h| h.min(c(b)));
            if lo[k] >= hi[k] {
                return Err(Error::InvalidInput(q.name()));
            }
            let start = u.guess.or(u.prior.map(|p| p.0));
            fit.x[k] = start.unwrap_or(base[q.index()]).max(lo[k]).min(hi[k]);
            if start.is_none() && q == Quantity::ElevationRad && self.arc == Arc::High {
                high_arc = Some(k);
            }
        }
        // The high arc starts from the steepest elevation that still reaches
        // every observation, which is always beyond the angle of greatest
        // height there, so the search stays on that side.
        if let Some(k) = high_arc {
            let mut trial = [zero; MAX_ROWS];
            let mut gap = c(0.002);
            for _ in 0..10 {
                fit.x[k] = (c(core::f64::consts::FRAC_PI_2) - gap)
                    .max(lo[k])
                    .min(hi[k]);
                if self.residuals_at(&base, &fit.x, &mut trial).is_ok() {
                    break;
                }
                gap = gap * c(2.0);
            }
        }

        let mut span = [zero; MAX_UNKNOWNS];
        for (k, w) in span.iter_mut().enumerate().take(self.unknowns.len()) {
            *w = hi[k] - lo[k];
        }
        Ok(Start {
            base,
            fit,
            lo,
            hi,
            span,
            rows,
        })
    }

    /// Says what the data determines, at the starting point and without
    /// solving: the rank, and which unknowns are free.
    ///
    /// This is a quick check of whether a problem is worth solving. Freedom
    /// can depend on where the trajectory is, so [`solve`](Self::solve)
    /// checks again at the solution.
    pub fn analyse(&self) -> Result<Analysis, Error> {
        let Start {
            base,
            mut fit,
            span,
            rows,
            ..
        } = self.start()?;
        self.linearize(&base, &mut fit)?;
        let n = self.unknowns.len();
        let mut scale = [R::zero(); MAX_UNKNOWNS];
        update_scale(&fit.jac, rows, n, &mut scale);
        let dec = decompose(&fit.jac, rows, n, &scale, &span);
        let (rank, free) = freedom(&dec, n);
        Ok(Analysis {
            unknowns: n,
            constraints: rows,
            rank,
            free,
        })
    }

    /// Normalised residuals and their derivatives at `fit.x`.
    fn linearize(&self, base: &Values<R>, fit: &mut Fit<R>) -> Result<(), Error> {
        // A few sizes cover everything, keeping the amount of code down.
        match self.unknowns.len() {
            0 | 1 => self.linearize_n::<1>(base, fit),
            2 => self.linearize_n::<2>(base, fit),
            3 | 4 => self.linearize_n::<4>(base, fit),
            5..=8 => self.linearize_n::<8>(base, fit),
            _ => self.linearize_n::<MAX_UNKNOWNS>(base, fit),
        }
    }

    fn linearize_n<const N: usize>(&self, base: &Values<R>, fit: &mut Fit<R>) -> Result<(), Error> {
        let values = seeded::<R, N>(base, self.unknowns.iter().map(|u| u.quantity), &fit.x);
        let mut out = [Dual::<R, N>::constant(R::zero()); MAX_OBSERVATIONS];
        self.evaluate(&values, self.observations, &mut out)?;
        let n = self.unknowns.len();
        for (i, o) in self.observations.iter().enumerate() {
            let sigma = o.sigma();
            fit.r[i] = (out[i].value - o.value) / sigma;
            for k in 0..n {
                fit.jac[i][k] = out[i].derivatives[k] / sigma;
            }
        }
        let mut i = self.observations.len();
        for (k, u) in self.unknowns.iter().enumerate() {
            if let Some((value, sigma)) = u.prior {
                fit.r[i] = (fit.x[k] - value) / sigma;
                for (j, x) in fit.jac[i].iter_mut().enumerate() {
                    *x = if j == k {
                        R::from_f64(1.0) / sigma
                    } else {
                        R::zero()
                    };
                }
                i += 1;
            }
        }
        Ok(())
    }

    /// Normalised residuals at `x`, without derivatives.
    fn residuals_at(&self, base: &Values<R>, x: &[R], r: &mut [R]) -> Result<(), Error> {
        let mut values = *base;
        for (u, &v) in self.unknowns.iter().zip(x) {
            values[u.quantity.index()] = v;
        }
        let mut out = [R::zero(); MAX_OBSERVATIONS];
        self.evaluate(&values, self.observations, &mut out)?;
        for (i, o) in self.observations.iter().enumerate() {
            r[i] = (out[i] - o.value) / o.sigma();
        }
        let mut i = self.observations.len();
        for (u, &v) in self.unknowns.iter().zip(x) {
            if let Some((value, sigma)) = u.prior {
                r[i] = (v - value) / sigma;
                i += 1;
            }
        }
        Ok(())
    }
}

/// The rank, and which unknowns take part in a free direction.
fn freedom<R: Real>(dec: &Decomposition<R>, n: usize) -> (usize, [bool; MAX_UNKNOWNS]) {
    let mut rank = 0;
    let mut free = [false; MAX_UNKNOWNS];
    for j in 0..n {
        if dec.active[j] {
            rank += 1;
        } else {
            for (k, f) in free.iter_mut().enumerate().take(n) {
                if dec.v[k][j].abs() > R::from_f64(PART) {
                    *f = true;
                }
            }
        }
    }
    (rank, free)
}

/// Values with unknown number `k` made dual variable `k`.
fn seeded<R: Real, const N: usize>(
    base: &Values<R>,
    unknowns: impl Iterator<Item = Quantity>,
    x: &[R],
) -> Values<Dual<R, N>> {
    let mut values = base.map(Dual::constant);
    for (k, q) in unknowns.enumerate() {
        values[q.index()] = Dual::variable(x[k], k);
    }
    values
}

/// Scales each unknown by the largest effect it has had on the residuals, so
/// that steps and singular values compare like with like. Zero means no
/// effect yet.
fn update_scale<R: Real>(jac: &Matrix<R>, rows: usize, n: usize, scale: &mut [R; MAX_UNKNOWNS]) {
    for (k, s) in scale.iter_mut().enumerate().take(n) {
        let norm = jac
            .iter()
            .take(rows)
            .fold(R::zero(), |sum, r| sum + r[k] * r[k])
            .sqrt();
        *s = s.max(norm);
    }
}

fn unit<R: Real>(scale: R) -> R {
    if scale > R::zero() {
        scale
    } else {
        R::from_f64(1.0)
    }
}

fn decompose<R: Real>(
    jac: &Matrix<R>,
    rows: usize,
    n: usize,
    scale: &[R; MAX_UNKNOWNS],
    span: &[R; MAX_UNKNOWNS],
) -> Decomposition<R> {
    let zero = R::zero();
    // An unknown that cannot move the data by even 1σ over its whole valid
    // range cannot be found from it. Leaving it out of the decomposition
    // keeps it from blurring the directions that can be found.
    let mut irrelevant = [false; MAX_UNKNOWNS];
    for k in 0..n {
        irrelevant[k] = scale[k] * span[k] < R::from_f64(1.0);
    }
    let mut us = [[zero; MAX_UNKNOWNS]; MAX_ROWS];
    for (dst, src) in us.iter_mut().zip(jac).take(rows) {
        for k in 0..n {
            dst[k] = if irrelevant[k] {
                zero
            } else {
                src[k] / unit(scale[k])
            };
        }
    }
    let mut v = [[zero; MAX_UNKNOWNS]; MAX_UNKNOWNS];
    let mut s = [zero; MAX_UNKNOWNS];
    svd(&mut us, rows, n, &mut v, &mut s);
    let largest = s.iter().take(n).fold(zero, |m, &x| m.max(x));
    // Derivatives carry rounding error of about √ε relative; anything smaller
    // than a few times that cannot be told apart from zero.
    let cut = largest * R::from_f64(3.0 * R::EPSILON.sqrt());
    let mut active = [false; MAX_UNKNOWNS];
    for (j, a) in active.iter_mut().enumerate().take(n) {
        // 1σ along direction j moves unknown k by v[k][j] / (s[j] scale[k]).
        // Only the unknowns that take a real part in it are checked.
        *a = s[j] > cut
            && (0..n).all(|k| {
                let part = v[k][j].abs();
                part <= R::from_f64(PART) || part / unit(scale[k]) <= s[j] * span[k]
            });
    }
    Decomposition {
        us,
        v,
        s,
        active,
        largest,
    }
}

impl<'a, R: Real> Solution<'a, R> {
    /// How well the data determines the unknowns.
    pub fn status(&self) -> Status {
        self.status
    }

    /// The solved unknowns, in the order of [`Problem::unknowns`].
    pub fn estimates(&self) -> &[Estimate<R>] {
        &self.estimates[..self.problem.unknowns.len()]
    }

    /// The estimate of one quantity, if it was an unknown.
    pub fn estimate(&self, quantity: Quantity) -> Option<&Estimate<R>> {
        self.estimates().iter().find(|e| e.quantity == quantity)
    }

    /// The value of any quantity: solved if it was unknown, otherwise as given.
    pub fn value(&self, quantity: Quantity) -> Result<R, Error> {
        let v = self.values[quantity.index()];
        if v.is_finite() {
            Ok(v)
        } else {
            self.problem.value(quantity)
        }
    }

    /// Covariance of unknowns `i` and `j`, by their index in
    /// [`Problem::unknowns`]. Leaves out the directions the data leaves free.
    pub fn covariance(&self, i: usize, j: usize) -> R {
        let mut sum = R::zero();
        for k in 0..self.problem.unknowns.len() {
            let s = self.s[k];
            if self.active[k] {
                sum = sum + self.v[i][k] * self.v[j][k] / (s * s);
            }
        }
        sum / (unit(self.scale[i]) * unit(self.scale[j]))
    }

    /// Correlation of unknowns `i` and `j`, from -1 to 1. Near ±1 means the
    /// data can hardly tell them apart.
    pub fn correlation(&self, i: usize, j: usize) -> R {
        self.covariance(i, j) / (self.covariance(i, i) * self.covariance(j, j)).sqrt()
    }

    /// How well each constraint is met: observations in order, then priors.
    pub fn residuals(&self) -> &[Residual<R>] {
        &self.residuals[..self.residual_count]
    }

    /// The worst-fitting constraint, in units of its σ.
    pub fn worst(&self) -> Option<&Residual<R>> {
        self.residuals()
            .iter()
            .fold(None, |worst: Option<&Residual<R>>, r| match worst {
                Some(w) if w.normalized().abs() >= r.normalized().abs() => Some(w),
                _ => Some(r),
            })
    }

    /// Rank of the problem: the number of independent combinations of
    /// unknowns that the data determines.
    pub fn rank(&self) -> usize {
        self.rank
    }

    /// Trajectory calculations the solve took.
    pub fn evaluations(&self) -> u32 {
        self.evaluations
    }

    /// The shot with every unknown at its solved value.
    pub fn shot(&self) -> Result<Shot<'_, R>, Error> {
        self.problem.assemble(&self.values, &self.storage)
    }

    /// Predicts a measure at a point of the solved trajectory, with its
    /// uncertainty.
    pub fn predict(&self, at: Event<R>, measure: Measure) -> Result<Prediction<R>, Error> {
        let o = Observation::new(at, measure, R::zero());
        match self.problem.unknowns.len() {
            0 | 1 => self.predict_n::<1>(o),
            2 => self.predict_n::<2>(o),
            3 | 4 => self.predict_n::<4>(o),
            5..=8 => self.predict_n::<8>(o),
            _ => self.predict_n::<MAX_UNKNOWNS>(o),
        }
    }

    fn predict_n<const N: usize>(&self, o: Observation<R>) -> Result<Prediction<R>, Error> {
        let values = self.seeded_values::<N>();
        let mut out = [Dual::<R, N>::constant(R::zero())];
        self.problem.evaluate(&values, &[o], &mut out)?;
        Ok(self.spread(&out[0]))
    }

    /// Every value, with each unknown made a dual variable.
    fn seeded_values<const N: usize>(&self) -> Values<Dual<R, N>> {
        let unknowns = self.problem.unknowns;
        let mut x = [R::zero(); MAX_UNKNOWNS];
        for (k, u) in unknowns.iter().enumerate() {
            x[k] = self.values[u.quantity.index()];
        }
        seeded::<R, N>(&self.values, unknowns.iter().map(|u| u.quantity), &x)
    }

    /// A value with its uncertainty, from its derivatives.
    fn spread<const N: usize>(&self, d: &Dual<R, N>) -> Prediction<R> {
        let n = self.problem.unknowns.len();
        let g = &d.derivatives;
        // Gradient per unit of each scaled unknown, then along each direction.
        let zero = R::zero();
        let mut scaled = [zero; MAX_UNKNOWNS];
        for k in 0..n {
            scaled[k] = g[k] / unit(self.scale[k]);
        }
        let size = sum_squares(&scaled[..n]).sqrt();
        let mut variance = zero;
        for j in 0..n {
            let along = (0..n).fold(zero, |sum, k| sum + scaled[k] * self.v[k][j]);
            let s = self.s[j];
            if self.active[j] {
                variance = variance + along * along / (s * s);
            } else if along.abs() > size * R::from_f64(0.01) {
                variance = R::from_f64(f64::INFINITY);
            }
        }
        Prediction {
            value: d.value,
            sigma: variance.sqrt(),
        }
    }

    /// Every place on the solved trajectory where `measure` passes through
    /// `value`, in flight order up to [`Shot::max_time_s`], with `asked`
    /// predicted at each. They are written to `out`; there may be none.
    ///
    /// The muzzle itself is never a crossing. Near a place where the measure
    /// only touches the value, two crossings merge, and their uncertainties
    /// grow without limit.
    pub fn crossings(
        &self,
        measure: Measure,
        value: R,
        asked: Measure,
        out: &mut [Crossing<R>],
    ) -> Result<Crossings, Error> {
        match self.problem.unknowns.len() {
            0 | 1 => self.crossings_n::<1>(measure, value, asked, out),
            2 => self.crossings_n::<2>(measure, value, asked, out),
            3 | 4 => self.crossings_n::<4>(measure, value, asked, out),
            5..=8 => self.crossings_n::<8>(measure, value, asked, out),
            _ => self.crossings_n::<MAX_UNKNOWNS>(measure, value, asked, out),
        }
    }

    fn crossings_n<const N: usize>(
        &self,
        measure_of: Measure,
        value: R,
        asked: Measure,
        out: &mut [Crossing<R>],
    ) -> Result<Crossings, Error> {
        let values = self.seeded_values::<N>();
        let mut storage = Storage::new();
        self.problem.fill(&values, &mut storage)?;
        let shot = self.problem.assemble(&values, &storage)?;
        let mass = self.problem.mass_kg.map(Dual::<R, N>::from);
        if asked == Measure::EnergyJ && mass.is_none() {
            return Err(Error::InvalidInput("mass_kg"));
        }
        let (measure_of, value) =
            match lift_event(Event::Crossing(measure_of, value, Direction::Either), mass)? {
                Event::Crossing(m, v, _) => (m, v),
                _ => unreachable!("a crossing stays a crossing"),
            };
        let mut flight = shot.fly()?;
        let mut count = 0;
        loop {
            let crossed = match flight.next_crossing(measure_of, value) {
                Ok(c) => c,
                Err(Error::NotReached) => {
                    return Ok(Crossings {
                        count,
                        complete: true,
                    });
                }
                Err(e) => return Err(e),
            };
            if count == out.len() {
                return Ok(Crossings {
                    count,
                    complete: false,
                });
            }
            let d = measure(&crossed.sample, asked, mass)?;
            out[count] = Crossing {
                direction: crossed.direction,
                prediction: self.spread(&d),
            };
            count += 1;
        }
    }

    /// The lowest and highest values of `measure` over the whole solved
    /// flight, up to [`Shot::max_time_s`]: what a measure that never
    /// crosses a value ran through instead.
    pub fn extent(&self, measure: Measure) -> Result<Extent<R>, Error> {
        let shot = self.shot()?;
        let mut flight = shot.fly()?;
        if measure != Measure::EnergyJ {
            return flight.extent(measure);
        }
        let mass = self.problem.mass_kg.ok_or(Error::InvalidInput("mass_kg"))?;
        let e = flight.extent(Measure::SpeedMps)?;
        let energy = |v: R| R::from_f64(0.5) * mass * v * v;
        Ok(Extent {
            min: energy(e.min),
            max: energy(e.max),
            first: energy(e.first),
            last: energy(e.last),
            ..e
        })
    }
}
