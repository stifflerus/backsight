// SPDX-License-Identifier: GPL-3.0-or-later
//! The constraint solver: weighted least squares by Levenberg-Marquardt, with
//! derivatives by automatic differentiation and a singular value
//! decomposition to tell what the data does and does not determine.
use crate::linalg::{MAX_ROWS, Matrix, Square, svd};
use crate::problem::{
    Arc, MAX_FACTS, MAX_SHOTS, MAX_UNKNOWNS, Point, Storage, Unknown, lift_event, measure,
};
use crate::{
    Direction, Dual, Error, Event, Extent, Fact, Measure, Problem, Quantity, Real, Shot, Stopped,
};

/// A fit that leaves a fact more than this many σ from its value misses it,
/// and is not a solution.
pub const MISSED_SIGMAS: f64 = 5.0;

/// An unknown takes part in a direction when its share of it is above this.
const PART: f64 = 0.1;

/// Most trajectory calculations in one solve.
const MAX_EVALUATIONS: u32 = 100;

/// A solved unknown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate<R> {
    /// Which shot's: 0 for the first, whose inputs every shot shares unless
    /// it changes them.
    pub shot: usize,
    /// Which quantity.
    pub quantity: Quantity,
    /// Its best value.
    pub value: R,
    /// Its 1σ uncertainty, from the uncertainties of the facts. Infinite if
    /// the facts leave it free to move, together with other free unknowns.
    /// That includes a combination the facts fix so loosely that some
    /// unknown's 1σ along it is wider than its whole valid range. The value
    /// of a free unknown is one among many: the one nearest the start.
    pub sigma: R,
}

impl<R: Real> Estimate<R> {
    /// Whether the facts leave it free: its σ is infinite.
    pub fn is_free(&self) -> bool {
        !self.sigma.is_finite()
    }
}

/// How well one fact is met by the solution. An exact fact about an input
/// fixes it and has none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Residual<R> {
    /// Which fact, by its index in [`Problem::facts`].
    pub fact: usize,
    /// Solved value minus the fact's value, in the fact's own unit.
    pub misfit: R,
    /// The 1σ uncertainty it was weighed by: [`Fact::weight_sigma`].
    pub sigma: R,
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
    /// Which unknowns, by their index in [`Problem::unknowns`], take part in
    /// a free combination that it depends on: what fixing would make
    /// [`sigma`](Self::sigma) finite.
    pub free: [bool; MAX_UNKNOWNS],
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

/// The result of [`Problem::solve`] or [`Problem::closest`].
#[derive(Clone, Debug)]
pub struct Solution<'a, R> {
    problem: Problem<'a, R>,
    values: Point<R>,
    storage: [Storage<R>; MAX_SHOTS],
    stopped: Option<Stopped>,
    unknowns: [Unknown; MAX_UNKNOWNS],
    unknown_count: usize,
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
    /// Number of facts weighed: all but those that fix an input.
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
    base: Point<R>,
    unknowns: [Unknown; MAX_UNKNOWNS],
    n: usize,
    /// The facts weighed, by index: one row each.
    rows_of: [usize; MAX_FACTS],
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
    /// Finds the values of the unknowns that best fit the facts, and says how
    /// well they are determined.
    ///
    /// Fails with [`Error::NoSolution`] if the search stops anywhere else than
    /// at a fit that meets every constraint within [`MISSED_SIGMAS`];
    /// [`closest`](Self::closest) then says where it got to.
    pub fn solve(&self) -> Result<Solution<'a, R>, Error> {
        let fit = self.closest()?;
        match fit.stopped {
            None => Ok(fit),
            Some(why) => Err(Error::NoSolution(why)),
        }
    }

    /// The closest fit the search found, solution or not:
    /// [`Solution::stopped`] tells which. [`Solution::residuals`] then says
    /// which facts it misses and by how much.
    ///
    /// It says nothing about whether another starting point would do better.
    /// Fails with [`Stopped::NotReached`] if the starting point does not reach
    /// the place of a fact, so that there is no fit at all.
    pub fn closest(&self) -> Result<Solution<'a, R>, Error> {
        let start = self.start()?;
        let Start {
            base,
            unknowns,
            n,
            rows_of,
            mut fit,
            lo,
            hi,
            span,
            rows,
        } = start;
        let c = R::from_f64;
        let zero = R::zero();
        let setup = Setup {
            base: &base,
            unknowns: &unknowns[..n],
            rows: &rows_of[..rows],
        };

        self.linearize_start(&setup, &mut fit)?;
        let mut evaluations = 1;
        let mut scale = [zero; MAX_UNKNOWNS];
        update_scale(&fit.jac, rows, n, &mut scale);
        let tolerance = c(R::EPSILON.sqrt());
        let mut lambda = zero;
        let mut cost = fit.cost(rows);
        let mut trial = [zero; MAX_ROWS];
        let mut exhausted = false;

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
                let better = match self.residuals_at(&setup, &next, &mut trial) {
                    Ok(()) => sum_squares(&trial[..rows]) < cost,
                    Err(_) => false,
                };
                if better {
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
            self.linearize(&setup, &mut fit)?;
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
        let mut stopped = exhausted.then_some(Stopped::StillChanging(MAX_EVALUATIONS));
        for (k, u) in setup.unknowns.iter().enumerate() {
            let push = free_step[k] * unit(scale[k]); // in σ, roughly
            if (fit.x[k] <= lo[k] && push < -tolerance) || (fit.x[k] >= hi[k] && push > tolerance) {
                stopped = Some(Stopped::AtBound(u.quantity));
                break;
            }
        }

        let mut solution = Solution {
            problem: *self,
            values: base,
            storage: [Storage::new(); MAX_SHOTS],
            stopped,
            unknowns,
            unknown_count: n,
            estimates: [Estimate {
                shot: 0,
                quantity: Quantity::MuzzleVelocityMps,
                value: zero,
                sigma: zero,
            }; MAX_UNKNOWNS],
            residuals: [Residual {
                fact: 0,
                misfit: zero,
                sigma: zero,
            }; MAX_ROWS],
            residual_count: rows,
            rank: 0,
            evaluations,
            v: dec.v,
            s: dec.s,
            scale,
            active: dec.active,
        };
        for (k, &u) in setup.unknowns.iter().enumerate() {
            self.set(&mut solution.values, u, fit.x[k]);
        }
        for shot in 0..self.shot_count() {
            let values = self.shot_values(&solution.values, shot);
            self.fill(&values, &mut solution.storage[shot])?;
        }

        let (rank, free) = freedom(&dec, n);
        solution.rank = rank;
        for (k, &u) in setup.unknowns.iter().enumerate() {
            let sigma = if free[k] {
                c(f64::INFINITY)
            } else {
                solution.covariance(k, k).sqrt()
            };
            solution.estimates[k] = Estimate {
                shot: u.shot,
                quantity: u.quantity,
                value: fit.x[k],
                sigma,
            };
        }

        for (i, &index) in setup.rows.iter().enumerate() {
            let sigma = self.facts[index].weight_sigma();
            solution.residuals[i] = Residual {
                fact: index,
                misfit: fit.r[i] * sigma,
                sigma,
            };
        }
        let missed = solution
            .worst()
            .is_some_and(|w| w.normalized().abs() > c(MISSED_SIGMAS));
        if missed && stopped.is_none() {
            solution.stopped = Some(Stopped::NoImprovement);
        }
        Ok(solution)
    }

    /// Checks the problem and sets up the starting point.
    fn start(&self) -> Result<Start<R>, Error> {
        self.validate()?;
        let c = R::from_f64;
        let zero = R::zero();
        let base = self.start_point();
        let (unknowns, n) = self.unknowns();
        // Every fact is weighed but the one exact fact that fixes each input.
        let mut rows_of = [0; MAX_FACTS];
        let mut rows = 0;
        for (i, f) in self.facts.iter().enumerate() {
            let fixing = self
                .fixed_by(f)
                .is_some_and(|u| self.facts[..i].iter().all(|g| self.fixed_by(g) != Some(u)));
            if !fixing {
                rows_of[rows] = i;
                rows += 1;
            }
        }

        let (mut lo, mut hi) = ([zero; MAX_UNKNOWNS], [zero; MAX_UNKNOWNS]);
        let mut fit = Fit {
            x: [zero; MAX_UNKNOWNS],
            r: [zero; MAX_ROWS],
            jac: [[zero; MAX_UNKNOWNS]; MAX_ROWS],
        };
        let mut high_arc = None;
        for (k, &u) in unknowns[..n].iter().enumerate() {
            let (a, b) = u.quantity.valid_range();
            lo[k] = c(a);
            hi[k] = c(b);
            fit.x[k] = self.get(&base, u).max(lo[k]).min(hi[k]);
            let told = self.facts.iter().any(|f| self.about(f) == Some(u));
            let elevation = Unknown {
                shot: 0,
                quantity: Quantity::ElevationRad,
            };
            if !told && u == elevation && self.arc == Arc::High {
                high_arc = Some(k);
            }
        }
        // The high arc starts from the steepest elevation that still reaches
        // every fact, which is always beyond the angle of greatest height
        // there, so the search stays on that side.
        if let Some(k) = high_arc {
            let setup = Setup {
                base: &base,
                unknowns: &unknowns[..n],
                rows: &rows_of[..rows],
            };
            let mut trial = [zero; MAX_ROWS];
            let mut gap = c(0.002);
            for _ in 0..10 {
                fit.x[k] = (c(core::f64::consts::FRAC_PI_2) - gap)
                    .max(lo[k])
                    .min(hi[k]);
                if self.residuals_at(&setup, &fit.x, &mut trial).is_ok() {
                    break;
                }
                gap = gap * c(2.0);
            }
        }

        let mut span = [zero; MAX_UNKNOWNS];
        for (k, w) in span.iter_mut().enumerate().take(n) {
            *w = hi[k] - lo[k];
        }
        Ok(Start {
            base,
            unknowns,
            n,
            rows_of,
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
            unknowns,
            n,
            rows_of,
            mut fit,
            span,
            rows,
            ..
        } = self.start()?;
        let setup = Setup {
            base: &base,
            unknowns: &unknowns[..n],
            rows: &rows_of[..rows],
        };
        self.linearize_start(&setup, &mut fit)?;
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

    /// [`linearize`](Self::linearize) at the starting point, where a fact
    /// out of reach ends the search before it begins.
    fn linearize_start(&self, setup: &Setup<'_, R>, fit: &mut Fit<R>) -> Result<(), Error> {
        self.linearize(setup, fit).map_err(|e| match e {
            Error::NotReached => Error::NoSolution(Stopped::NotReached),
            e => e,
        })
    }

    /// Normalised residuals and their derivatives at `fit.x`.
    fn linearize(&self, setup: &Setup<'_, R>, fit: &mut Fit<R>) -> Result<(), Error> {
        // A few sizes cover everything, keeping the amount of code down.
        match setup.unknowns.len() {
            0 | 1 => self.linearize_n::<1>(setup, fit),
            2 => self.linearize_n::<2>(setup, fit),
            3 | 4 => self.linearize_n::<4>(setup, fit),
            5..=8 => self.linearize_n::<8>(setup, fit),
            _ => self.linearize_n::<MAX_UNKNOWNS>(setup, fit),
        }
    }

    fn linearize_n<const N: usize>(
        &self,
        setup: &Setup<'_, R>,
        fit: &mut Fit<R>,
    ) -> Result<(), Error> {
        let point = seeded::<R, N>(self, setup.base, setup.unknowns, &fit.x);
        let mut out = [Dual::<R, N>::constant(R::zero()); MAX_FACTS];
        self.evaluate(&point, self.facts, &mut out)?;
        for (i, &index) in setup.rows.iter().enumerate() {
            let f = &self.facts[index];
            let sigma = f.weight_sigma();
            fit.r[i] = (out[index].value - f.value) / sigma;
            for k in 0..setup.unknowns.len() {
                fit.jac[i][k] = out[index].derivatives[k] / sigma;
            }
        }
        Ok(())
    }

    /// Normalised residuals at `x`, without derivatives.
    fn residuals_at(&self, setup: &Setup<'_, R>, x: &[R], r: &mut [R]) -> Result<(), Error> {
        let mut point = *setup.base;
        for (&u, &v) in setup.unknowns.iter().zip(x) {
            self.set(&mut point, u, v);
        }
        let mut out = [R::zero(); MAX_FACTS];
        self.evaluate(&point, self.facts, &mut out)?;
        for (i, &index) in setup.rows.iter().enumerate() {
            let f = &self.facts[index];
            r[i] = (out[index] - f.value) / f.weight_sigma();
        }
        Ok(())
    }
}

/// What a fit works on: every input's value, which of them are unknown, and
/// which facts are weighed.
struct Setup<'s, R> {
    base: &'s Point<R>,
    unknowns: &'s [Unknown],
    rows: &'s [usize],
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

/// The point with unknown number `k` at `x[k]`, made dual variable `k`.
fn seeded<R: Real, const N: usize>(
    problem: &Problem<'_, R>,
    base: &Point<R>,
    unknowns: &[Unknown],
    x: &[R],
) -> Point<Dual<R, N>> {
    let mut point = Point {
        shared: base.shared.map(Dual::constant),
        changed: base.changed.map(Dual::constant),
    };
    for (k, &u) in unknowns.iter().enumerate() {
        problem.set(&mut point, u, Dual::variable(x[k], k));
    }
    point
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
    /// Why this is not a solution, or `None` if it is one. Never set in what
    /// [`Problem::solve`] gives.
    pub fn stopped(&self) -> Option<Stopped> {
        self.stopped
    }

    /// The solved unknowns, in the order of [`Problem::unknowns`].
    pub fn estimates(&self) -> &[Estimate<R>] {
        &self.estimates[..self.n()]
    }

    fn n(&self) -> usize {
        self.unknown_count
    }

    /// The estimate of one quantity of the first shot, if it was an
    /// unknown.
    pub fn estimate(&self, quantity: Quantity) -> Option<&Estimate<R>> {
        self.estimate_in(0, quantity)
    }

    /// The estimate of one quantity of a shot, if it was an unknown: the
    /// shot's own if it changes it, or else the first shot's.
    pub fn estimate_in(&self, shot: usize, quantity: Quantity) -> Option<&Estimate<R>> {
        let u = self.problem.owner(shot, quantity);
        self.estimates()
            .iter()
            .find(|e| e.shot == u.shot && e.quantity == u.quantity)
    }

    /// The value of any quantity of the first shot: solved if it was
    /// unknown, otherwise as given.
    pub fn value(&self, quantity: Quantity) -> Result<R, Error> {
        self.value_in(0, quantity)
    }

    /// The value of any quantity of a shot.
    pub fn value_in(&self, shot: usize, quantity: Quantity) -> Result<R, Error> {
        let v = self
            .problem
            .get(&self.values, self.problem.owner(shot, quantity));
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
        for k in 0..self.n() {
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

    /// How well each fact is met, in the order of [`Problem::facts`], leaving
    /// out the exact facts that fix inputs.
    pub fn residuals(&self) -> &[Residual<R>] {
        &self.residuals[..self.residual_count]
    }

    /// The sum of the squared misfits, each in units of its σ: about the
    /// number of facts beyond the unknowns, for a good fit.
    pub fn chi_squared(&self) -> R {
        self.residuals()
            .iter()
            .fold(R::zero(), |sum, r| sum + r.normalized() * r.normalized())
    }

    /// The worst-fitting fact, in units of its σ.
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

    /// The first shot with every unknown at its solved value.
    pub fn shot(&self) -> Result<Shot<'_, R>, Error> {
        self.shot_in(0)
    }

    /// A shot with every unknown at its solved value.
    pub fn shot_in(&self, shot: usize) -> Result<Shot<'_, R>, Error> {
        let storage = self.storage.get(shot).ok_or(Error::InvalidInput("shot"))?;
        let values = self.problem.shot_values(&self.values, shot);
        self.problem.assemble(&values, storage)
    }

    /// Predicts a measure at a point of the solved first shot, with its
    /// uncertainty.
    pub fn predict(&self, at: Event<R>, measure: Measure) -> Result<Prediction<R>, Error> {
        self.predict_in(0, at, measure)
    }

    /// Predicts a measure at a point of a solved shot, with its uncertainty.
    pub fn predict_in(
        &self,
        shot: usize,
        at: Event<R>,
        measure: Measure,
    ) -> Result<Prediction<R>, Error> {
        if shot >= MAX_SHOTS {
            return Err(Error::InvalidInput("shot"));
        }
        let o = Fact::measure(at, measure, R::zero()).in_shot(shot);
        match self.n() {
            0 | 1 => self.predict_n::<1>(o),
            2 => self.predict_n::<2>(o),
            3 | 4 => self.predict_n::<4>(o),
            5..=8 => self.predict_n::<8>(o),
            _ => self.predict_n::<MAX_UNKNOWNS>(o),
        }
    }

    fn predict_n<const N: usize>(&self, o: Fact<R>) -> Result<Prediction<R>, Error> {
        let point = self.seeded_point::<N>();
        let mut out = [Dual::<R, N>::constant(R::zero())];
        self.problem.evaluate(&point, &[o], &mut out)?;
        Ok(self.spread(&out[0]))
    }

    /// Every value, with each unknown made a dual variable.
    fn seeded_point<const N: usize>(&self) -> Point<Dual<R, N>> {
        let unknowns = &self.unknowns[..self.n()];
        let mut x = [R::zero(); MAX_UNKNOWNS];
        for (k, &u) in unknowns.iter().enumerate() {
            x[k] = self.problem.get(&self.values, u);
        }
        seeded::<R, N>(&self.problem, &self.values, unknowns, &x)
    }

    /// A value with its uncertainty, from its derivatives.
    fn spread<const N: usize>(&self, d: &Dual<R, N>) -> Prediction<R> {
        let n = self.n();
        let g = &d.derivatives;
        // Gradient per unit of each scaled unknown, then along each direction.
        let zero = R::zero();
        let mut scaled = [zero; MAX_UNKNOWNS];
        for k in 0..n {
            scaled[k] = g[k] / unit(self.scale[k]);
        }
        let size = sum_squares(&scaled[..n]).sqrt();
        let mut variance = zero;
        let mut free = [false; MAX_UNKNOWNS];
        for j in 0..n {
            let along = (0..n).fold(zero, |sum, k| sum + scaled[k] * self.v[k][j]);
            let s = self.s[j];
            if self.active[j] {
                variance = variance + along * along / (s * s);
            } else if along.abs() > size * R::from_f64(0.01) {
                variance = R::from_f64(f64::INFINITY);
                for (k, f) in free.iter_mut().enumerate().take(n) {
                    *f |= self.v[k][j].abs() > R::from_f64(PART);
                }
            }
        }
        Prediction {
            value: d.value,
            sigma: variance.sqrt(),
            free,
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
        self.crossings_in(0, measure, value, asked, out)
    }

    /// [`crossings`](Self::crossings) in a shot.
    pub fn crossings_in(
        &self,
        shot: usize,
        measure: Measure,
        value: R,
        asked: Measure,
        out: &mut [Crossing<R>],
    ) -> Result<Crossings, Error> {
        if shot >= MAX_SHOTS {
            return Err(Error::InvalidInput("shot"));
        }
        let how = (shot, measure, value, asked);
        match self.n() {
            0 | 1 => self.crossings_n::<1>(how, out),
            2 => self.crossings_n::<2>(how, out),
            3 | 4 => self.crossings_n::<4>(how, out),
            5..=8 => self.crossings_n::<8>(how, out),
            _ => self.crossings_n::<MAX_UNKNOWNS>(how, out),
        }
    }

    fn crossings_n<const N: usize>(
        &self,
        (shot, measure_of, value, asked): (usize, Measure, R, Measure),
        out: &mut [Crossing<R>],
    ) -> Result<Crossings, Error> {
        let point = self.seeded_point::<N>();
        let values = self.problem.shot_values(&point, shot);
        let mut storage = Storage::new();
        self.problem.fill(&values, &mut storage)?;
        let shot = self.problem.assemble(&values, &storage)?;
        let mass = self.problem.mass(&values);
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
        self.extent_in(0, measure)
    }

    /// [`extent`](Self::extent) in a shot.
    pub fn extent_in(&self, shot: usize, measure: Measure) -> Result<Extent<R>, Error> {
        let model = self.shot_in(shot)?;
        let mut flight = model.fly()?;
        if measure != Measure::EnergyJ {
            return flight.extent(measure);
        }
        let values = self.problem.shot_values(&self.values, shot);
        let mass = self
            .problem
            .mass(&values)
            .ok_or(Error::InvalidInput("mass_kg"))?;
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
