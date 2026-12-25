// SPDX-License-Identifier: GPL-3.0-or-later
//! Small arms exterior ballistics engine.
//!
//! This crate does no I/O, allocates no memory, holds no global state and needs
//! no operating system. Everything is generic over [`Real`], so it runs in
//! either `f32` or `f64`.
//!
//! # Conventions
//!
//! All values are SI, and field names carry their unit. The [`units`] module
//! converts to and from customary units.
//!
//! Positions are relative to the **line of sight**: `x` is distance along it,
//! `y` is height above it, and `z` is distance to its right. The origin is the
//! sight, so the muzzle is at `y = -sight_height_m`.
//!
//! # Example
//!
//! ```
//! use backsight_core::*;
//!
//! let mut shot = Shot::new(
//!     Drag::table(&G7, BallisticCoefficient::from_lb_in2(0.300)),
//!     823.0_f64,
//!     Atmosphere::icao(0.0)?,
//! );
//! shot.sight_height_m = 0.05;
//! shot.elevation_rad = shot.zero_elevation(units::yards(100.0), 0.0)?;
//!
//! let hit = shot.at_distance(units::yards(1000.0))?;
//! let up = units::to_mil(hit.elevation_correction_rad().unwrap());
//! assert!((9.0..9.5).contains(&up));
//! # Ok::<(), Error>(())
//! ```
//!
//! # Solving
//!
//! A [`Problem`] describes a shot by what is known: a list of [`Fact`]s.
//! Every input no exact fact fixes is unknown. Here the zero and two observed
//! drops are known, along with everything but the elevation and the
//! ballistic coefficient:
//!
//! ```
//! use backsight_core::*;
//!
//! let bc = BallisticCoefficient::from_lb_in2(0.250);
//! let mut shot = Shot::new(Drag::table(&G7, bc), 823.0_f64, Atmosphere::icao(0.0)?);
//! shot.sight_height_m = 0.05;
//!
//! let at = |yards| Event::distance(units::yards(yards));
//! let facts = [
//!     Fact::exact(Quantity::MuzzleVelocityMps, 823.0),
//!     Fact::exact(Quantity::SightHeightM, 0.05),
//!     Fact::exact(Quantity::AzimuthRad, 0.0),
//!     Fact::exact(Quantity::LookAngleRad, 0.0),
//!     Fact::exact(Quantity::CrosswindMps, 0.0),
//!     Fact::exact(Quantity::TailwindMps, 0.0),
//!     Fact::measure(at(100.0), Measure::HeightM, 0.0),
//!     Fact::measure(at(600.0), Measure::ElevationCorrectionRad, units::mil(4.30)),
//!     Fact::measure(at(1000.0), Measure::ElevationCorrectionRad, units::mil(9.25)),
//! ];
//! let mut problem = Problem::new(shot);
//! problem.facts = &facts;
//!
//! let solution = problem.solve()?;
//! // Three facts weighed for two unknowns: one more than needed.
//! assert_eq!(solution.residuals().len(), 3);
//! let fitted = solution.estimate(Quantity::BallisticCoefficientKgM2).unwrap();
//! let bc = BallisticCoefficient::from_kg_m2(fitted.value).lb_in2();
//! assert!((0.29..0.31).contains(&bc));
//! // Each drop is known to its typical ±0.1 mil, which gives BC to about ±2 %.
//! assert!(fitted.sigma / fitted.value < 0.03);
//! # Ok::<(), Error>(())
//! ```
#![no_std]

mod atmosphere;
mod drag;
mod dual;
mod error;
mod flight;
mod linalg;
pub mod problem;
mod real;
mod shot;
mod solve;
pub mod units;
mod vec3;

pub use atmosphere::Atmosphere;
pub use drag::{BallisticCoefficient, BcBand, Drag, DragTable, G1, G7};
pub use dual::Dual;
pub use error::{Error, Stopped};
pub use flight::{Crossed, Direction, Event, Extent, Flight, RangeTable, Sample};
pub use problem::{Arc, Derived, Fact, Measure, Problem, Quantity, Subject, Unknown, Weather};
pub use real::Real;
pub use shot::{Shot, WindSegment};
pub use solve::{
    Analysis, Crossing, Crossings, Estimate, MISSED_SIGMAS, Prediction, Residual, Solution,
};
pub use vec3::Vec3;
