// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Real;
use core::cmp::Ordering;
use core::ops::{Add, Div, Mul, Neg, Sub};

/// A number that carries its own derivatives with respect to `N` inputs.
///
/// This is forward-mode automatic differentiation: running any calculation in
/// `Dual` instead of `f32` or `f64` gives exact derivatives of the calculation
/// as written, with no step size to choose. Finite differences lose most of
/// their digits in `f32`; these keep nearly all of them.
///
/// Comparisons look only at the value, so branches in a calculation take the
/// same path as they would without derivatives.
///
/// ```
/// use backsight_core::*;
///
/// // How drop at 500 m changes with muzzle velocity.
/// let v0 = Dual::<f64, 1>::variable(823.0, 0);
/// let shot = Shot::new(
///     Drag::table(&G7, BallisticCoefficient::from_lb_in2(Dual::from(0.3))),
///     v0,
///     Atmosphere::icao(Dual::from(0.0))?,
/// );
/// let height = shot.at_distance(Dual::from(500.0))?.position_m.y;
/// assert!(height.derivatives[0] > 0.0, "faster bullets drop less");
/// # Ok::<(), Error>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Dual<R, const N: usize> {
    /// The value itself.
    pub value: R,
    /// Its derivative with respect to each input.
    pub derivatives: [R; N],
}

impl<R: Real, const N: usize> Dual<R, N> {
    /// A constant: all derivatives zero.
    pub fn constant(value: R) -> Self {
        Self {
            value,
            derivatives: [R::zero(); N],
        }
    }

    /// Input number `index`: its derivative with respect to itself is one.
    pub fn variable(value: R, index: usize) -> Self {
        let mut d = Self::constant(value);
        d.derivatives[index] = R::from_f64(1.0);
        d
    }

    /// Applies the chain rule for a function whose derivative here is `slope`.
    fn chain(self, value: R, slope: R) -> Self {
        Self {
            value,
            derivatives: self.derivatives.map(|d| d * slope),
        }
    }

    fn zip(self, other: Self, value: R, f: impl Fn(R, R) -> R) -> Self {
        let mut derivatives = self.derivatives;
        for (d, o) in derivatives.iter_mut().zip(other.derivatives) {
            *d = f(*d, o);
        }
        Self { value, derivatives }
    }
}

impl<R: Real, const N: usize> From<R> for Dual<R, N> {
    fn from(value: R) -> Self {
        Self::constant(value)
    }
}

impl<R: Real, const N: usize> PartialEq for Dual<R, N> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<R: Real, const N: usize> PartialOrd for Dual<R, N> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.value.partial_cmp(&other.value)
    }
}

impl<R: Real, const N: usize> Add for Dual<R, N> {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        self.zip(o, self.value + o.value, |a, b| a + b)
    }
}

impl<R: Real, const N: usize> Sub for Dual<R, N> {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        self.zip(o, self.value - o.value, |a, b| a - b)
    }
}

// The product and quotient rules need other operators inside these.
#[allow(clippy::suspicious_arithmetic_impl)]
impl<R: Real, const N: usize> Mul for Dual<R, N> {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        let (a, b) = (self.value, o.value);
        self.zip(o, a * b, |da, db| da * b + a * db)
    }
}

#[allow(clippy::suspicious_arithmetic_impl)]
impl<R: Real, const N: usize> Div for Dual<R, N> {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        let (a, b) = (self.value, o.value);
        let q = a / b;
        self.zip(o, q, |da, db| (da - q * db) / b)
    }
}

impl<R: Real, const N: usize> Neg for Dual<R, N> {
    type Output = Self;
    fn neg(self) -> Self {
        self.chain(-self.value, R::from_f64(-1.0))
    }
}

impl<R: Real, const N: usize> Real for Dual<R, N> {
    const ANGLE_TOLERANCE: f64 = R::ANGLE_TOLERANCE;
    const EPSILON: f64 = R::EPSILON;

    fn from_f64(value: f64) -> Self {
        Self::constant(R::from_f64(value))
    }
    fn from_f32(value: f32) -> Self {
        Self::constant(R::from_f32(value))
    }
    fn is_finite(self) -> bool {
        self.value.is_finite() && self.derivatives.iter().all(|d| d.is_finite())
    }
    fn sqrt(self) -> Self {
        let s = self.value.sqrt();
        // The slope is infinite at zero; treat it as flat rather than poison
        // everything downstream with infinities.
        let slope = if s > R::zero() {
            R::from_f64(0.5) / s
        } else {
            R::zero()
        };
        self.chain(s, slope)
    }
    fn sin(self) -> Self {
        self.chain(self.value.sin(), self.value.cos())
    }
    fn cos(self) -> Self {
        self.chain(self.value.cos(), -self.value.sin())
    }
    fn atan2(self, x: Self) -> Self {
        let (y0, x0) = (self.value, x.value);
        let r2 = x0 * x0 + y0 * y0;
        let value = y0.atan2(x0);
        if r2 > R::zero() {
            self.zip(x, value, |dy, dx| (x0 * dy - y0 * dx) / r2)
        } else {
            Self::constant(value)
        }
    }
    fn exp(self) -> Self {
        let e = self.value.exp();
        self.chain(e, e)
    }
    fn powf(self, power: Self) -> Self {
        let (x, p) = (self.value, power.value);
        let value = x.powf(p);
        let base_slope = p * x.powf(p - R::from_f64(1.0));
        let zero = R::zero();
        if power.derivatives.iter().all(|&d| d == zero) {
            return self.chain(value, base_slope);
        }
        let power_slope = value * x.ln();
        self.zip(power, value, |dx, dp| base_slope * dx + power_slope * dp)
    }
    fn ln(self) -> Self {
        self.chain(self.value.ln(), R::from_f64(1.0) / self.value)
    }
}
