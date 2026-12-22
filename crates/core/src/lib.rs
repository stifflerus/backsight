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
#![no_std]

mod atmosphere;
mod drag;
mod error;
mod flight;
mod real;
mod shot;
pub mod units;
mod vec3;

pub use atmosphere::Atmosphere;
pub use drag::{BallisticCoefficient, BcBand, Drag, DragTable, G1, G7};
pub use error::Error;
pub use flight::{Event, Flight, RangeTable, Sample};
pub use real::Real;
pub use shot::{Shot, WindSegment};
pub use vec3::Vec3;
