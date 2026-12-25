// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Error, Measure, Real, Shot, Vec3};

/// The projectile at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample<R> {
    /// Time since leaving the muzzle.
    pub time_s: R,
    /// Height above the sight, straight up rather than square to the line of
    /// sight: the same as the height, for a level shot.
    pub rise_m: R,
    /// Position relative to the line of sight.
    pub position_m: Vec3<R>,
    /// Velocity relative to the ground.
    pub velocity_mps: Vec3<R>,
    /// Speed through the air as a multiple of the local speed of sound.
    pub mach: R,
}

impl<R: Real> Sample<R> {
    /// Speed relative to the ground.
    pub fn speed_mps(&self) -> R {
        self.velocity_mps.norm()
    }
    /// Kinetic energy for a projectile of the given mass.
    pub fn energy_j(&self, mass_kg: R) -> R {
        let v = self.speed_mps();
        R::from_f64(0.5) * mass_kg * v * v
    }
    /// Momentum for a projectile of the given mass.
    pub fn momentum_kg_mps(&self, mass_kg: R) -> R {
        mass_kg * self.speed_mps()
    }
    /// Angle to aim **up** to hit the line of sight here. `None` at the muzzle.
    pub fn elevation_correction_rad(&self) -> Option<R> {
        self.correction(self.position_m.y)
    }
    /// Angle to aim **right** to hit the line of sight here. `None` at the muzzle.
    pub fn windage_correction_rad(&self) -> Option<R> {
        self.correction(self.position_m.z)
    }
    fn correction(&self, offset: R) -> Option<R> {
        let x = self.position_m.x;
        (x > R::zero()).then(|| -offset.atan2(x))
    }
}

/// Which way a measure passes through a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Increasing through the value.
    Rising,
    /// Decreasing through the value.
    Falling,
    /// Either way: whichever comes next.
    Either,
}

/// A point on the trajectory to look for: where a measure passes through a
/// value, or where it is highest. Every place is one of the two; the
/// constructors name the common ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<R> {
    /// Where a measure passes through a value, in the measure's SI unit.
    ///
    /// With a direction, being exactly at the value while moving that way
    /// counts, so a distance or a time can be the muzzle itself. With
    /// [`Direction::Either`] the measure must first leave the value: a
    /// crossing is a change of side. A [`Flight`] cannot work out an energy,
    /// which needs a mass; a [`Problem`](crate::Problem) turns an energy into
    /// the equivalent speed.
    Crossing(Measure, R, Direction),
    /// Where a measure stops rising: the highest point. Only positions
    /// ([`Measure::HeightM`], [`Measure::WindageM`], [`Measure::RiseM`] and
    /// [`Measure::DistanceM`]) can be asked for.
    Highest(Measure),
}

impl<R: Real> Event<R> {
    /// A distance along the line of sight, in metres.
    pub fn distance(distance_m: R) -> Self {
        Event::Crossing(Measure::DistanceM, distance_m, Direction::Rising)
    }
    /// A time since leaving the muzzle, in seconds.
    pub fn time(time_s: R) -> Self {
        Event::Crossing(Measure::TimeS, time_s, Direction::Rising)
    }
    /// The distance, if this is a distance.
    pub fn as_distance(&self) -> Option<R> {
        match *self {
            Event::Crossing(Measure::DistanceM, d, Direction::Rising) => Some(d),
            _ => None,
        }
    }
    /// The time, if this is a time.
    pub fn as_time(&self) -> Option<R> {
        match *self {
            Event::Crossing(Measure::TimeS, t, Direction::Rising) => Some(t),
            _ => None,
        }
    }
    /// The highest point above the line of sight.
    pub fn max_ordinate() -> Self {
        Event::Highest(Measure::HeightM)
    }
    /// The highest point above the ground (the same, for a level shot).
    pub fn apex() -> Self {
        Event::Highest(Measure::RiseM)
    }
    /// Rising through the line of sight: the near zero.
    pub fn near_zero() -> Self {
        Event::Crossing(Measure::HeightM, R::zero(), Direction::Rising)
    }
    /// Falling through the line of sight: the far zero.
    pub fn far_zero() -> Self {
        Event::Crossing(Measure::HeightM, R::zero(), Direction::Falling)
    }
    /// Slowing through a Mach number. Around 1.2 is the start of transonic flight.
    pub fn mach_below(mach: R) -> Self {
        Event::Crossing(Measure::Mach, mach, Direction::Falling)
    }
    /// Rising to a height above the line of sight, in metres. Only a height
    /// above the muzzle's can be risen to.
    pub fn rising_to(height_m: R) -> Self {
        Event::Crossing(Measure::HeightM, height_m, Direction::Rising)
    }
    /// Falling to a height above the line of sight, in metres.
    pub fn falling_to(height_m: R) -> Self {
        Event::Crossing(Measure::HeightM, height_m, Direction::Falling)
    }
}

/// A crossing found by [`Flight::next_crossing`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossed<R> {
    /// The projectile at the crossing.
    pub sample: Sample<R>,
    /// Which way the measure was going: [`Direction::Rising`] or
    /// [`Direction::Falling`].
    pub direction: Direction,
}

/// The lowest and highest value of a measure over a whole flight, from
/// [`Flight::extent`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent<R> {
    /// Lowest value, at the end of a calculation step.
    pub min: R,
    /// Highest value, at the end of a calculation step.
    pub max: R,
    /// Value at the muzzle, or for an angle to dial, at the end of the first step.
    pub first: R,
    /// Value at the end of the flight.
    pub last: R,
    /// Flight time at the end: [`Shot::max_time_s`].
    pub end_time_s: R,
}

#[derive(Clone, Copy)]
struct State<R> {
    time: R,
    position: Vec3<R>,
    velocity: Vec3<R>,
    acceleration: Vec3<R>,
}

/// A projectile in flight.
///
/// Each call to [`advance_to`](Self::advance_to) carries on from where the last
/// one ended, so several points can be found in a single pass.
#[derive(Clone)]
pub struct Flight<'a, R> {
    shot: Shot<'a, R>,
    gravity: Vec3<R>,
    sin_look: R,
    cos_look: R,
    /// The wind for the current step, and its place in `shot.wind`.
    wind: Vec3<R>,
    wind_index: usize,
    start: State<R>,
    end: State<R>,
    /// How far through the current step we are, from 0 to 1.
    progress: R,
}

impl<'a, R: Real> Flight<'a, R> {
    /// `shot` must already be validated.
    pub(crate) fn new(shot: Shot<'a, R>) -> Self {
        let zero = R::zero();
        let none = Vec3::new(zero, zero, zero);
        let v = shot.muzzle_velocity_mps;
        let level = v * shot.elevation_rad.cos();
        let start = State {
            time: zero,
            position: Vec3::new(zero, -shot.sight_height_m, zero),
            velocity: Vec3::new(
                level * shot.azimuth_rad.cos(),
                v * shot.elevation_rad.sin(),
                level * shot.azimuth_rad.sin(),
            ),
            acceleration: none,
        };
        let mut flight = Self {
            gravity: shot.level_to_sight(zero, -shot.gravity_mps2, zero),
            sin_look: shot.look_angle_rad.sin(),
            cos_look: shot.look_angle_rad.cos(),
            wind: none,
            wind_index: 0,
            start,
            end: start,
            progress: R::from_f64(1.0),
            shot,
        };
        flight.load_wind();
        flight.end.acceleration = flight.acceleration(start.position, start.velocity).0;
        flight.start = flight.end;
        flight
    }

    /// Carries on to the next occurrence of an event.
    ///
    /// If this fails with [`Error::NotReached`], the flight has been used up.
    pub fn advance_to(&mut self, event: Event<R>) -> Result<Sample<R>, Error> {
        match event {
            Event::Crossing(measure, value, direction) => self
                .cross(measure, value, direction, true)
                .map(|crossed| crossed.sample),
            Event::Highest(measure) => {
                if !matches!(
                    measure,
                    Measure::HeightM | Measure::WindageM | Measure::RiseM | Measure::DistanceM
                ) {
                    return Err(Error::InvalidInput("event"));
                }
                self.find(event, false)
            }
        }
    }

    /// Carries on to the next place where `measure` passes through `value`,
    /// either way, and says which way it went. Call it again to find the
    /// next one; [`Error::NotReached`] means there are no more before
    /// [`Shot::max_time_s`].
    pub fn next_crossing(&mut self, measure: Measure, value: R) -> Result<Crossed<R>, Error> {
        self.cross(measure, value, Direction::Either, false)
    }

    fn cross(
        &mut self,
        measure: Measure,
        value: R,
        direction: Direction,
        here_counts: bool,
    ) -> Result<Crossed<R>, Error> {
        let zero = R::zero();
        if !value.is_finite() {
            return Err(Error::InvalidInput("event"));
        }
        if measure == Measure::EnergyJ {
            return Err(Error::InvalidInput("mass_kg"));
        }
        // Either way means away from the side the measure is on now. Exactly
        // on the value, it means away from the side it is heading to, and
        // being there does not count.
        let here_counts = here_counts && direction != Direction::Either;
        let direction = match direction {
            Direction::Either => {
                let now = self.interpolate(self.progress);
                let gap = self.level(measure, &now) - value;
                let side = if gap == zero {
                    self.level_rate(measure, &now)
                } else {
                    gap
                };
                if side > zero {
                    Direction::Falling
                } else {
                    Direction::Rising
                }
            }
            d => d,
        };
        let sample = self.find(Event::Crossing(measure, value, direction), here_counts)?;
        Ok(Crossed { sample, direction })
    }

    /// Carries on to where `gap` turns from below zero to zero or more. If
    /// `here_counts`, being exactly there now while moving the right way
    /// counts too.
    fn find(&mut self, event: Event<R>, here_counts: bool) -> Result<Sample<R>, Error> {
        let one = R::from_f64(1.0);
        let zero = R::zero();
        let now = self.interpolate(self.progress);
        // `gap` is below zero before the event and zero or more after it.
        let mut before = self.gap(event, &now);
        if here_counts && before == zero && self.gap_rate(event, &now) > zero {
            return Ok(self.sample_at(event, self.progress));
        }
        loop {
            let after = self.gap(event, &self.end);
            if before < zero && after >= zero {
                let (mut lo, mut hi) = (self.progress, one);
                // Halving ends when no number lies between the two bounds.
                for _ in 0..64 {
                    let mid = (lo + hi) * R::from_f64(0.5);
                    if !(mid > lo && mid < hi) {
                        break;
                    }
                    if self.gap(event, &self.interpolate(mid)) < zero {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                self.progress = hi;
                return Ok(self.sample_at(event, hi));
            }
            if self.end.time >= self.shot.max_time_s {
                self.progress = one;
                return Err(Error::NotReached);
            }
            self.step();
            before = after;
        }
    }

    /// The lowest and highest values of a measure from here to the end of
    /// the flight, at the end of each calculation step. This uses the flight up.
    pub fn extent(&mut self, measure: Measure) -> Result<Extent<R>, Error> {
        if measure == Measure::EnergyJ {
            return Err(Error::InvalidInput("mass_kg"));
        }
        let angle = matches!(
            measure,
            Measure::ElevationCorrectionRad | Measure::WindageCorrectionRad
        );
        let mut state = self.interpolate(self.progress);
        let mut seen: Option<Extent<R>> = None;
        loop {
            // An angle to dial is not defined at the muzzle.
            if !angle || state.position.x > R::zero() {
                let v = self.level(measure, &state);
                seen = Some(match seen {
                    None => Extent {
                        min: v,
                        max: v,
                        first: v,
                        last: v,
                        end_time_s: state.time,
                    },
                    Some(e) => Extent {
                        min: e.min.min(v),
                        max: e.max.max(v),
                        last: v,
                        end_time_s: state.time,
                        ..e
                    },
                });
            }
            if self.end.time >= self.shot.max_time_s {
                self.progress = R::from_f64(1.0);
                return seen.ok_or(Error::NotReached);
            }
            self.step();
            state = self.end;
        }
    }

    /// The value of a measure in a state. Energy is never asked for.
    fn level(&self, measure: Measure, s: &State<R>) -> R {
        let p = s.position;
        match measure {
            Measure::ElevationCorrectionRad => -p.y.atan2(p.x),
            Measure::WindageCorrectionRad => -p.z.atan2(p.x),
            Measure::HeightM | Measure::WindageM | Measure::RiseM | Measure::DistanceM => {
                self.position(measure, p)
            }
            Measure::SpeedMps | Measure::EnergyJ => s.velocity.norm(),
            Measure::TimeS => s.time,
            Measure::Mach => self.acceleration(p, s.velocity).1,
        }
    }

    /// How fast a measure changes with time.
    fn level_rate(&self, measure: Measure, s: &State<R>) -> R {
        let (p, v, a) = (s.position, s.velocity, s.acceleration);
        // d/dt of -atan2(q, x).
        let turn = |q: R, dq: R| -(p.x * dq - q * v.x) / (p.x * p.x + q * q);
        match measure {
            Measure::HeightM | Measure::WindageM | Measure::RiseM | Measure::DistanceM => {
                self.position(measure, v)
            }
            Measure::ElevationCorrectionRad => turn(p.y, v.y),
            Measure::WindageCorrectionRad => turn(p.z, v.z),
            Measure::SpeedMps | Measure::EnergyJ => (v.x * a.x + v.y * a.y + v.z * a.z) / v.norm(),
            Measure::TimeS => R::from_f64(1.0),
            // Ignores the slow change in the speed of sound with height.
            Measure::Mach => {
                let w = v - self.wind;
                let sound = self.shot.atmosphere.at_height(self.vertical(p)).1;
                (w.x * a.x + w.y * a.y + w.z * a.z) / (w.norm() * sound)
            }
        }
    }

    /// The part of a position, or of its rate of change, that a position
    /// measure is about. Other measures have none.
    fn position(&self, measure: Measure, p: Vec3<R>) -> R {
        match measure {
            Measure::HeightM => p.y,
            Measure::WindageM => p.z,
            Measure::RiseM => self.vertical(p),
            Measure::DistanceM => p.x,
            _ => unreachable!("only positions have a part of a position"),
        }
    }

    fn gap(&self, event: Event<R>, s: &State<R>) -> R {
        match event {
            Event::Highest(m) => -self.level_rate(m, s),
            Event::Crossing(m, v, Direction::Falling) => v - self.level(m, s),
            Event::Crossing(m, v, _) => self.level(m, s) - v,
        }
    }

    /// How fast `gap` grows with time.
    fn gap_rate(&self, event: Event<R>, s: &State<R>) -> R {
        let a = s.acceleration;
        match event {
            Event::Highest(m) => -self.position(m, a),
            Event::Crossing(m, _, Direction::Falling) => -self.level_rate(m, s),
            Event::Crossing(m, _, _) => self.level_rate(m, s),
        }
    }

    /// The sample where `event` happens, `u` of the way through the step.
    ///
    /// Halving finds where the event happens, but the result carries no
    /// information on how that place moves when the inputs change. One Newton
    /// step in time puts it back: its size is next to nothing, but in [`Dual`]
    /// arithmetic it makes the derivatives those of the event itself.
    ///
    /// [`Dual`]: crate::Dual
    fn sample_at(&self, event: Event<R>, u: R) -> Sample<R> {
        let mut s = self.interpolate(u);
        let rate = self.gap_rate(event, &s);
        if rate.abs() > R::zero() && rate.is_finite() {
            let dt = -self.gap(event, &s) / rate;
            s.time = s.time + dt;
            s.position = s.position + s.velocity * dt;
            s.velocity = s.velocity + s.acceleration * dt;
        }
        Sample {
            time_s: s.time,
            rise_m: self.vertical(s.position),
            position_m: s.position,
            velocity_mps: s.velocity,
            mach: self.acceleration(s.position, s.velocity).1,
        }
    }

    /// The true vertical part of a line-of-sight vector.
    fn vertical(&self, v: Vec3<R>) -> R {
        v.x * self.sin_look + v.y * self.cos_look
    }

    fn load_wind(&mut self) {
        if let Some(w) = self.shot.wind.get(self.wind_index) {
            self.wind = self.shot.level_to_sight(w.tail_mps, w.up_mps, w.right_mps);
        }
    }

    /// Acceleration and Mach number.
    fn acceleration(&self, position: Vec3<R>, velocity: Vec3<R>) -> (Vec3<R>, R) {
        let (density, sound) = self.shot.atmosphere.at_height(self.vertical(position));
        let through_air = velocity - self.wind;
        let speed = through_air.norm();
        let mach = speed / sound;
        let slowing = density * self.shot.drag.factor(speed, mach);
        (self.gravity - through_air * slowing, mach)
    }

    /// Takes one fourth-order Runge-Kutta step.
    fn step(&mut self) {
        let c = R::from_f64;
        let s0 = self.end;
        let mut a0 = s0.acceleration;

        // Move on to the wind at this distance.
        let last = self.shot.wind.len().saturating_sub(1);
        let previous = self.wind_index;
        while self.wind_index < last && s0.position.x >= self.shot.wind[self.wind_index].until_m {
            self.wind_index += 1;
        }
        if self.wind_index != previous {
            self.load_wind();
            a0 = self.acceleration(s0.position, s0.velocity).0;
        }

        // The time cap only matters when almost stationary, near a steep apex.
        let mut h = (self.shot.step_m / s0.velocity.norm().max(c(1.0))).min(c(0.05));
        // End the step where the wind changes, so the change is not smeared.
        if self.wind_index < last && s0.velocity.x > c(0.0) {
            let to_boundary = self.shot.wind[self.wind_index].until_m - s0.position.x;
            h = h.min((to_boundary / s0.velocity.x).max(h * c(0.02)));
        }

        let half = h * c(0.5);
        let v1 = s0.velocity;
        let v2 = v1 + a0 * half;
        let a1 = self.acceleration(s0.position + v1 * half, v2).0;
        let v3 = v1 + a1 * half;
        let a2 = self.acceleration(s0.position + v2 * half, v3).0;
        let v4 = v1 + a2 * h;
        let a3 = self.acceleration(s0.position + v3 * h, v4).0;
        let sixth = h / c(6.0);
        let position = s0.position + (v1 + (v2 + v3) * c(2.0) + v4) * sixth;
        let velocity = v1 + (a0 + (a1 + a2) * c(2.0) + a3) * sixth;

        self.start = State {
            acceleration: a0,
            ..s0
        };
        self.end = State {
            time: s0.time + h,
            position,
            velocity,
            acceleration: self.acceleration(position, velocity).0,
        };
        self.progress = c(0.0);
    }

    /// The state part-way through the current step, by cubic interpolation.
    fn interpolate(&self, u: R) -> State<R> {
        let (s, e) = (&self.start, &self.end);
        if u >= R::from_f64(1.0) {
            return *e;
        }
        let h = e.time - s.time;
        let cubic = |p0: Vec3<R>, d0: Vec3<R>, p1: Vec3<R>, d1: Vec3<R>| {
            // Built up from p0, which keeps rounding error small.
            let c = R::from_f64;
            let rise = p1 - p0;
            let b = rise * c(3.0) - (d0 * c(2.0) + d1) * h;
            let a = (d0 + d1) * h - rise * c(2.0);
            p0 + (d0 * h + (b + a * u) * u) * u
        };
        State {
            time: s.time + h * u,
            position: cubic(s.position, s.velocity, e.position, e.velocity),
            velocity: cubic(s.velocity, s.acceleration, e.velocity, e.acceleration),
            acceleration: s.acceleration + (e.acceleration - s.acceleration) * u,
        }
    }
}

/// Samples at evenly spaced distances. Stops after the first failure.
#[derive(Clone)]
pub struct RangeTable<'a, R> {
    flight: Flight<'a, R>,
    start: R,
    end: R,
    step: R,
    row: u32,
    done: bool,
}

impl<'a, R: Real> RangeTable<'a, R> {
    pub(crate) fn new(flight: Flight<'a, R>, start: R, end: R, step: R) -> Self {
        Self {
            flight,
            start,
            end,
            step,
            row: 0,
            done: false,
        }
    }
}

impl<R: Real> Iterator for RangeTable<'_, R> {
    type Item = Result<Sample<R>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        // Multiplying rather than adding up steps avoids drift.
        let distance = self.start + self.step * R::from_f64(self.row as f64);
        // A sliver of slack, so that rounding does not drop the last row.
        if self.done || distance > self.end + self.step * R::from_f64(1e-3) {
            return None;
        }
        self.row += 1;
        let result = self.flight.advance_to(Event::distance(distance));
        self.done = result.is_err();
        Some(result)
    }
}
