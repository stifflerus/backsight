// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Quantity;

/// Why a calculation could not be completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// An input is missing, not finite or outside its valid range. Names the input.
    InvalidInput(&'static str),
    /// The projectile never got to the requested point within the flight time limit.
    NotReached,
    /// No launch elevation up to 45° puts the projectile on the zero point; or,
    /// when solving, the best fit is a dead end that still misses the
    /// constraints, such as a target beyond maximum range.
    Unreachable,
    /// The solver ran out of iterations without settling on an answer.
    NoConvergence,
    /// The best fit lies on a bound of this unknown: the data wants a value
    /// outside the range allowed.
    AtBound(Quantity),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::InvalidInput(name) => write!(f, "invalid input: {name}"),
            Error::NotReached => f.write_str("projectile does not reach the requested point"),
            Error::Unreachable => f.write_str("no launch elevation reaches the target"),
            Error::NoConvergence => f.write_str("solver did not converge"),
            Error::AtBound(q) => write!(f, "best fit is at a bound of {}", q.name()),
        }
    }
}

impl core::error::Error for Error {}
