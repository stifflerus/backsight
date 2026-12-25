// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    Atmosphere, Drag, Error, Event, Flight, Quantity, RangeTable, Real, Sample, Stopped, Vec3,
};

/// Wind over one stretch of the range. Directions are relative to a shooter
/// facing the target, and level with the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSegment<R> {
    /// Distance at which this segment ends. The last segment's wind carries on
    /// past its end.
    pub until_m: R,
    /// Speed towards the target; negative is a headwind.
    pub tail_mps: R,
    /// Upward speed.
    pub up_mps: R,
    /// Speed towards the shooter's right.
    pub right_mps: R,
}

impl<R: Real> WindSegment<R> {
    /// Level wind by the direction it blows **from**: 0 is a headwind (12
    /// o'clock), and a quarter turn (π/2) is from the right (3 o'clock).
    pub fn blowing_from(until_m: R, speed_mps: R, direction_rad: R) -> Self {
        Self {
            until_m,
            tail_mps: -(speed_mps * direction_rad.cos()),
            up_mps: R::zero(),
            right_mps: -(speed_mps * direction_rad.sin()),
        }
    }
}

/// Everything that determines one trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot<'a, R> {
    /// How the projectile is slowed by air.
    pub drag: Drag<'a, R>,
    /// Speed at the muzzle.
    pub muzzle_velocity_mps: R,
    /// Air at the shooter.
    pub atmosphere: Atmosphere<R>,
    /// Wind segments in order of distance. Empty means still air.
    pub wind: &'a [WindSegment<R>],
    /// Height of the sight above the bore.
    pub sight_height_m: R,
    /// Angle of the line of sight above horizontal; negative is downhill.
    pub look_angle_rad: R,
    /// Angle of the bore above the line of sight. This belongs to the rifle and
    /// its sight setting, so keep it when conditions change.
    pub elevation_rad: R,
    /// Angle of the bore to the right of the line of sight.
    pub azimuth_rad: R,
    /// Acceleration due to gravity.
    pub gravity_mps2: R,
    /// Distance covered by each calculation step.
    pub step_m: R,
    /// Flight time at which the calculation gives up.
    pub max_time_s: R,
}

impl<'a, R: Real> Shot<'a, R> {
    /// A level shot with these defaults: still air, the bore on the line of
    /// sight and parallel to it, standard gravity, 10 m steps, 30 s time limit.
    pub fn new(drag: Drag<'a, R>, muzzle_velocity_mps: R, atmosphere: Atmosphere<R>) -> Self {
        let zero = R::zero();
        Self {
            drag,
            muzzle_velocity_mps,
            atmosphere,
            wind: &[],
            sight_height_m: zero,
            look_angle_rad: zero,
            elevation_rad: zero,
            azimuth_rad: zero,
            gravity_mps2: R::from_f64(9.806_65),
            step_m: R::from_f64(10.0),
            max_time_s: R::from_f64(30.0),
        }
    }

    /// Starts following the projectile from the muzzle.
    pub fn fly(&self) -> Result<Flight<'a, R>, Error> {
        self.validate()?;
        Ok(Flight::new(*self))
    }

    /// The projectile at a distance along the line of sight.
    pub fn at_distance(&self, distance_m: R) -> Result<Sample<R>, Error> {
        self.fly()?.advance_to(Event::distance(distance_m))
    }

    /// The projectile at each distance from `start_m` to `end_m`, every `step_m`.
    pub fn range_table(&self, start_m: R, end_m: R, step_m: R) -> Result<RangeTable<'a, R>, Error> {
        if !(step_m.is_finite() && step_m > R::zero()) {
            return Err(Error::InvalidInput("table step"));
        }
        if !(start_m >= R::zero() && end_m.is_finite()) {
            return Err(Error::InvalidInput("table range"));
        }
        Ok(RangeTable::new(self.fly()?, start_m, end_m, step_m))
    }

    /// Finds the `elevation_rad` that puts the projectile `height_m` above the
    /// line of sight at `distance_m`, on the low arc. Zeroing is `height_m = 0`.
    ///
    /// This shot's own `elevation_rad` is ignored and left unchanged.
    pub fn zero_elevation(&self, distance_m: R, height_m: R) -> Result<R, Error> {
        if !(distance_m.is_finite() && distance_m > R::zero()) {
            return Err(Error::InvalidInput("zero distance"));
        }
        if !height_m.is_finite() {
            return Err(Error::InvalidInput("zero height"));
        }
        let c = R::from_f64;
        let mut shot = *self;
        // Angular miss for a given elevation.
        let mut miss = |elevation: R| {
            shot.elevation_rad = elevation;
            match shot.at_distance(distance_m) {
                Ok(s) => Ok((s.position_m.y - height_m) / distance_m),
                Err(Error::NotReached) => Err(Error::NoSolution(Stopped::NotReached)),
                Err(e) => Err(e),
            }
        };

        const TRIES: u32 = 20;
        // Secant method, starting from the flat-fire slope of one.
        let mut elevation = R::zero();
        let mut error = miss(elevation)?;
        let mut slope = c(1.0);
        let mut best = (error.abs(), elevation);
        for _ in 0..TRIES {
            if best.0 <= c(R::ANGLE_TOLERANCE) {
                break;
            }
            let next = elevation - error / slope;
            if next.abs() > c(core::f64::consts::FRAC_PI_4) {
                return Err(Error::NoSolution(Stopped::AtBound(
                    crate::problem::Unknown {
                        shot: 0,
                        quantity: Quantity::ElevationRad,
                    },
                )));
            }
            let next_error = miss(next)?;
            let change = next - elevation;
            // Too small a change would make the slope mostly rounding error.
            if change.abs() > c(1e-5) {
                slope = (next_error - error) / change;
                if slope <= c(0.0) {
                    return Err(Error::NoSolution(Stopped::NoImprovement));
                }
            }
            elevation = next;
            error = next_error;
            if error.abs() < best.0 {
                best = (error.abs(), elevation);
            }
        }
        // 1e-6 rad is 1 mm at 1 km.
        if best.0 <= c(1e-6) {
            Ok(best.1)
        } else {
            Err(Error::NoSolution(Stopped::StillChanging(TRIES)))
        }
    }

    fn validate(&self) -> Result<(), Error> {
        let zero = R::zero();
        let c = R::from_f64;
        let check = |ok: bool, name| {
            if ok {
                Ok(())
            } else {
                Err(Error::InvalidInput(name))
            }
        };
        let right_angle = c(core::f64::consts::FRAC_PI_2 + 1e-6);

        self.drag.validate()?;
        let v = self.muzzle_velocity_mps;
        check(v > zero && v <= c(3_000.0), "muzzle_velocity_mps")?;
        check(self.sight_height_m.abs() <= c(1.0), "sight_height_m")?;
        check(self.look_angle_rad.abs() <= right_angle, "look_angle_rad")?;
        check(self.elevation_rad.abs() <= right_angle, "elevation_rad")?;
        check(self.azimuth_rad.abs() <= right_angle, "azimuth_rad")?;
        let g = self.gravity_mps2;
        check(g >= zero && g <= c(30.0), "gravity_mps2")?;
        check(self.step_m >= c(0.01) && self.step_m <= c(50.0), "step_m")?;
        let t = self.max_time_s;
        check(t > zero && t <= c(300.0), "max_time_s")?;
        let calm = |w: R| w.abs() <= c(100.0);
        check(
            self.wind.iter().all(|w| {
                w.until_m.is_finite() && calm(w.tail_mps) && calm(w.up_mps) && calm(w.right_mps)
            }) && self.wind.windows(2).all(|w| w[0].until_m < w[1].until_m),
            "wind",
        )
    }

    /// Rotates a (level, up, right) vector into the line-of-sight frame.
    pub(crate) fn level_to_sight(&self, level: R, up: R, right: R) -> Vec3<R> {
        let (sin, cos) = (self.look_angle_rad.sin(), self.look_angle_rad.cos());
        Vec3::new(level * cos + up * sin, up * cos - level * sin, right)
    }
}
