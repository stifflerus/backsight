// SPDX-License-Identifier: GPL-3.0-or-later
use core::fmt::Debug;
use core::ops::{Add, Div, Mul, Neg, Sub};

/// The number type used for a calculation: `f32` or `f64`.
pub trait Real:
    Copy
    + Debug
    + PartialOrd
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    /// Angular tolerance, in radians, that iterative solves aim for.
    const ANGLE_TOLERANCE: f64;
    /// The gap between 1 and the next larger number of this precision.
    const EPSILON: f64;

    /// Converts a constant.
    fn from_f64(value: f64) -> Self;
    /// Converts a drag table entry.
    fn from_f32(value: f32) -> Self;
    /// True unless infinite or NaN.
    fn is_finite(self) -> bool;
    /// Square root.
    fn sqrt(self) -> Self;
    /// Sine of an angle in radians.
    fn sin(self) -> Self;
    /// Cosine of an angle in radians.
    fn cos(self) -> Self;
    /// Angle in radians of the point (`x`, `self`).
    fn atan2(self, x: Self) -> Self;
    /// Exponential.
    fn exp(self) -> Self;
    /// `self` raised to `power`.
    fn powf(self, power: Self) -> Self;
    /// Natural logarithm.
    fn ln(self) -> Self;

    /// Zero.
    fn zero() -> Self {
        Self::from_f64(0.0)
    }
    /// Absolute value.
    fn abs(self) -> Self {
        if self < Self::zero() { -self } else { self }
    }
    /// The smaller of two values.
    fn min(self, other: Self) -> Self {
        if other < self { other } else { self }
    }
    /// The larger of two values.
    fn max(self, other: Self) -> Self {
        if other > self { other } else { self }
    }
}

macro_rules! impl_real {
    ($t:ty, $tol:expr, $sqrt:ident, $sin:ident, $cos:ident, $atan2:ident, $exp:ident, $pow:ident, $ln:ident) => {
        impl Real for $t {
            const ANGLE_TOLERANCE: f64 = $tol;
            const EPSILON: f64 = <$t>::EPSILON as f64;
            fn from_f64(value: f64) -> Self {
                value as $t
            }
            fn from_f32(value: f32) -> Self {
                value as $t
            }
            fn is_finite(self) -> bool {
                <$t>::is_finite(self)
            }
            fn sqrt(self) -> Self {
                libm::$sqrt(self)
            }
            fn sin(self) -> Self {
                libm::$sin(self)
            }
            fn cos(self) -> Self {
                libm::$cos(self)
            }
            fn atan2(self, x: Self) -> Self {
                libm::$atan2(self, x)
            }
            fn exp(self) -> Self {
                libm::$exp(self)
            }
            fn powf(self, power: Self) -> Self {
                libm::$pow(self, power)
            }
            fn ln(self) -> Self {
                libm::$ln(self)
            }
        }
    };
}

impl_real!(f32, 1e-7, sqrtf, sinf, cosf, atan2f, expf, powf, logf);
impl_real!(f64, 1e-12, sqrt, sin, cos, atan2, exp, pow, log);
