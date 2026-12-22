// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Real;
use core::ops::{Add, Mul, Sub};

/// A vector in the line-of-sight frame: along, above and right of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3<R> {
    /// Along the line of sight.
    pub x: R,
    /// Above the line of sight.
    pub y: R,
    /// To the right of the line of sight.
    pub z: R,
}

impl<R: Real> Vec3<R> {
    /// Creates a vector from its components.
    pub fn new(x: R, y: R, z: R) -> Self {
        Self { x, y, z }
    }
    /// Length of the vector.
    pub fn norm(self) -> R {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

impl<R: Real> Add for Vec3<R> {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl<R: Real> Sub for Vec3<R> {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl<R: Real> Mul<R> for Vec3<R> {
    type Output = Self;
    fn mul(self, k: R) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}
