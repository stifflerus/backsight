// SPDX-License-Identifier: GPL-3.0-or-later
use crate::problem::Unknown;

/// Why a calculation could not be completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// An input is missing, not finite or outside its valid range. Names the input.
    InvalidInput(&'static str),
    /// The projectile never got to the requested point within the flight time limit.
    NotReached,
    /// The search found no solution, for the reason given. That does not prove
    /// that there is none: it follows one trajectory from one starting point.
    NoSolution(Stopped),
}

/// Why a search stopped without a solution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stopped {
    /// A trajectory it had to start from never got to where a constraint is.
    NotReached,
    /// It settled where no small change fits any better, but a constraint is
    /// still missed.
    NoImprovement,
    /// The fit wants a value of this input outside the range allowed.
    AtBound(Unknown),
    /// It was still changing after this many trajectories, the most allowed.
    StillChanging(u32),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::InvalidInput(name) => write!(f, "invalid input: {name}"),
            Error::NotReached => f.write_str("projectile does not reach the requested point"),
            Error::NoSolution(why) => write!(f, "no solution found: {why}"),
        }
    }
}

impl core::fmt::Display for Stopped {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Stopped::NotReached => f.write_str("the first trajectory never got there"),
            Stopped::NoImprovement => f.write_str("no small change fits any better"),
            Stopped::AtBound(u) if u.shot > 0 => {
                write!(f, "{} in shot {} hit its limit", u.quantity.name(), u.shot)
            }
            Stopped::AtBound(u) => write!(f, "{} hit its limit", u.quantity.name()),
            Stopped::StillChanging(n) => write!(f, "still changing after {n} trajectories"),
        }
    }
}

impl core::error::Error for Error {}
