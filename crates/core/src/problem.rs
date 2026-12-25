// SPDX-License-Identifier: GPL-3.0-or-later
//! Describing a problem by what is known: quantities, unknowns and observations.
//!
//! The limits and default uncertainties used by the solver are constants here.
use crate::atmosphere::station_pressure;
use crate::{
    Atmosphere, BallisticCoefficient, BcBand, Drag, Error, Event, Real, Sample, Shot, WindSegment,
};

/// Most unknowns in one problem: every quantity in the registry.
pub const MAX_UNKNOWNS: usize = Quantity::COUNT;
/// Most observations in one problem.
pub const MAX_OBSERVATIONS: usize = 24;
/// Most wind segments in a shot that is being solved.
pub const MAX_WIND_SEGMENTS: usize = 8;
/// Most BC bands in a shot that is being solved.
pub const MAX_BC_BANDS: usize = 8;

/// Default 1σ of an angle observation: 0.1 mil.
pub const DEFAULT_ANGLE_SIGMA_RAD: f64 = 1e-4;
/// Default 1σ of a height or windage observation at a known distance, per
/// metre of distance: the same 0.1 mil, but never less than
/// [`MIN_POSITION_SIGMA_M`].
pub const DEFAULT_POSITION_SIGMA_PER_M: f64 = 1e-4;
/// Smallest default 1σ of a height or windage at a known distance: 1 mm.
pub const MIN_POSITION_SIGMA_M: f64 = 1e-3;
/// Default 1σ of a height or windage at an event whose distance is not known
/// in advance: 1 cm.
pub const DEFAULT_POSITION_SIGMA_M: f64 = 0.01;
/// Default 1σ of a speed observation: 1 m/s, typical of a chronograph.
pub const DEFAULT_SPEED_SIGMA_MPS: f64 = 1.0;
/// Default 1σ of a time observation: 1 ms.
pub const DEFAULT_TIME_SIGMA_S: f64 = 1e-3;
/// Default 1σ of a distance observation: 1 m.
pub const DEFAULT_DISTANCE_SIGMA_M: f64 = 1.0;
/// Default 1σ of an energy observation, as a fraction of its value: 1 %.
pub const DEFAULT_ENERGY_SIGMA_FRACTION: f64 = 0.01;
/// Default 1σ of a Mach number observation: 0.01.
pub const DEFAULT_MACH_SIGMA: f64 = 0.01;

/// A physical value that a problem can fix or solve for.
///
/// Each name ends in its SI unit. Every quantity has a valid range, which also
/// bounds the solver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Quantity {
    /// [`Shot::muzzle_velocity_mps`].
    MuzzleVelocityMps,
    /// The ballistic coefficient in kg/m². With BC bands, this is the first
    /// band's, and the others keep their ratio to it.
    BallisticCoefficientKgM2,
    /// [`Shot::elevation_rad`]: bore above line of sight.
    ElevationRad,
    /// [`Shot::azimuth_rad`]: bore right of line of sight.
    AzimuthRad,
    /// [`Shot::sight_height_m`].
    SightHeightM,
    /// [`Shot::look_angle_rad`].
    LookAngleRad,
    /// Wind towards the shooter's right, the same over the whole range. Needs a
    /// shot with at most one wind segment.
    CrosswindMps,
    /// Wind towards the target, the same over the whole range. Needs a shot
    /// with at most one wind segment.
    TailwindMps,
    /// Air temperature at the shooter. Needs [`Problem::weather`].
    TemperatureK,
    /// Station pressure: actual, not corrected to sea level. Needs
    /// [`Problem::weather`].
    StationPressurePa,
    /// Relative humidity, 0 to 1. Needs [`Problem::weather`].
    Humidity,
}

impl Quantity {
    /// Number of quantities.
    pub const COUNT: usize = 11;

    /// Its name, as used in error messages.
    pub fn name(self) -> &'static str {
        match self {
            Quantity::MuzzleVelocityMps => "muzzle_velocity_mps",
            Quantity::BallisticCoefficientKgM2 => "ballistic_coefficient_kg_m2",
            Quantity::ElevationRad => "elevation_rad",
            Quantity::AzimuthRad => "azimuth_rad",
            Quantity::SightHeightM => "sight_height_m",
            Quantity::LookAngleRad => "look_angle_rad",
            Quantity::CrosswindMps => "crosswind_mps",
            Quantity::TailwindMps => "tailwind_mps",
            Quantity::TemperatureK => "temperature_k",
            Quantity::StationPressurePa => "station_pressure_pa",
            Quantity::Humidity => "humidity",
        }
    }

    /// Lowest and highest valid value.
    pub fn valid_range(self) -> (f64, f64) {
        let right = core::f64::consts::FRAC_PI_2;
        match self {
            Quantity::MuzzleVelocityMps => (1.0, 3_000.0),
            Quantity::BallisticCoefficientKgM2 => (1.0, 5_000.0),
            Quantity::ElevationRad | Quantity::AzimuthRad | Quantity::LookAngleRad => {
                (-right, right)
            }
            Quantity::SightHeightM => (-1.0, 1.0),
            Quantity::CrosswindMps | Quantity::TailwindMps => (-100.0, 100.0),
            Quantity::TemperatureK => (200.0, 340.0),
            Quantity::StationPressurePa => (20_000.0, 120_000.0),
            Quantity::Humidity => (0.0, 1.0),
        }
    }

    /// The 1σ uncertainty above which a solved value is too vague to rely on,
    /// making the problem [weakly determined](crate::Status::WeaklyDetermined).
    pub fn weak_sigma<R: Real>(self, value: R) -> R {
        let c = R::from_f64;
        match self {
            Quantity::MuzzleVelocityMps => value.abs() * c(0.02),
            Quantity::BallisticCoefficientKgM2 => value.abs() * c(0.1),
            Quantity::ElevationRad | Quantity::AzimuthRad => c(1e-3),
            Quantity::LookAngleRad => c(core::f64::consts::PI / 180.0),
            Quantity::SightHeightM => c(0.005),
            Quantity::CrosswindMps | Quantity::TailwindMps => c(1.0),
            Quantity::TemperatureK => c(5.0),
            Quantity::StationPressurePa => c(2_000.0),
            Quantity::Humidity => c(0.25),
        }
    }

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

/// Weather at the shooter, from which the air is worked out. Unlike a fixed
/// [`Atmosphere`], its parts can be unknowns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather<R> {
    /// Actual pressure where the shooter stands, not corrected to sea level.
    pub station_pressure_pa: R,
    /// Air temperature.
    pub temperature_k: R,
    /// Relative humidity, 0 to 1.
    pub humidity: R,
}

impl<R: Real> Weather<R> {
    /// From sea-level-corrected pressure, as in weather reports, and altitude.
    pub fn from_sea_level_pressure(
        pressure_pa: R,
        altitude_m: R,
        temperature_k: R,
        humidity: R,
    ) -> Result<Self, Error> {
        Ok(Self {
            station_pressure_pa: station_pressure(pressure_pa, altitude_m)?,
            temperature_k,
            humidity,
        })
    }

    /// The air this weather gives.
    pub fn atmosphere(&self) -> Result<Atmosphere<R>, Error> {
        Atmosphere::from_station_pressure(
            self.station_pressure_pa,
            self.temperature_k,
            self.humidity,
        )
    }
}

/// A quantity to solve for, or one known only to within an uncertainty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unknown<R> {
    /// What it is.
    pub quantity: Quantity,
    /// Where to start looking. If `None`: the prior's value if there is one,
    /// otherwise the problem's current value. On the [high arc](Arc::High),
    /// elevation instead starts from the steepest angle that reaches every
    /// observation.
    pub guess: Option<R>,
    /// Lowest value allowed, on top of the quantity's valid range.
    pub lower: Option<R>,
    /// Highest value allowed, on top of the quantity's valid range.
    pub upper: Option<R>,
    /// What is already known about it, as (value, 1σ). This makes it a soft
    /// constraint: the solver may move it, at a cost.
    pub prior: Option<(R, R)>,
}

impl<R: Real> Unknown<R> {
    /// A quantity about which nothing is known.
    pub fn new(quantity: Quantity) -> Self {
        Self {
            quantity,
            guess: None,
            lower: None,
            upper: None,
            prior: None,
        }
    }

    /// A quantity known to be `value`, with a 1σ uncertainty of `sigma`.
    pub fn known(quantity: Quantity, value: R, sigma: R) -> Self {
        Self {
            prior: Some((value, sigma)),
            ..Self::new(quantity)
        }
    }

    /// Sets the starting value.
    pub fn with_guess(mut self, guess: R) -> Self {
        self.guess = Some(guess);
        self
    }

    /// Limits the values the solver may try.
    pub fn with_bounds(mut self, lower: R, upper: R) -> Self {
        self.lower = Some(lower);
        self.upper = Some(upper);
        self
    }
}

/// What is measured in an [`Observation`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// Height above the line of sight.
    HeightM,
    /// Distance right of the line of sight.
    WindageM,
    /// Height above the sight straight up, rather than square to the line of
    /// sight: the same as [`HeightM`](Self::HeightM) for a level shot. Its
    /// highest point is the apex.
    RiseM,
    /// Angle to aim up to hit, as dialled on a sight: positive when the
    /// projectile is below the line of sight.
    ElevationCorrectionRad,
    /// Angle to aim right to hit.
    WindageCorrectionRad,
    /// Distance along the line of sight. Useful with events, such as where the
    /// projectile goes subsonic.
    DistanceM,
    /// Speed relative to the ground.
    SpeedMps,
    /// Time since leaving the muzzle.
    TimeS,
    /// Kinetic energy. Needs [`Problem::mass_kg`].
    EnergyJ,
    /// Speed through the air as a multiple of the local speed of sound.
    Mach,
}

/// Something seen or measured at one point of the trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation<R> {
    /// Where on the trajectory.
    pub at: Event<R>,
    /// What was measured.
    pub measure: Measure,
    /// The measured value.
    pub value: R,
    /// Its 1σ uncertainty. `None` uses a default for the measure; see
    /// [`default_sigma`](Self::default_sigma).
    pub sigma: Option<R>,
}

impl<R: Real> Observation<R> {
    /// An observation with the default uncertainty.
    pub fn new(at: Event<R>, measure: Measure, value: R) -> Self {
        Self {
            at,
            measure,
            value,
            sigma: None,
        }
    }

    /// A zero: the projectile is on the line of sight at `distance_m`.
    pub fn zero(distance_m: R) -> Self {
        Self::new(Event::distance(distance_m), Measure::HeightM, R::zero())
    }

    /// Sets the 1σ uncertainty.
    pub fn with_sigma(mut self, sigma: R) -> Self {
        self.sigma = Some(sigma);
        self
    }

    /// The uncertainty used when none is given: 0.1 mil for angles; the same
    /// angle times the distance for heights and windage at a distance (at
    /// least 1 mm), or 1 cm at other events; 1 m/s, 1 ms, 1 m, and 1 % of an
    /// energy, 0.01 of a Mach number. The constants are in this module.
    pub fn default_sigma(&self) -> R {
        let c = R::from_f64;
        match self.measure {
            Measure::HeightM | Measure::WindageM | Measure::RiseM => match self.at.as_distance() {
                Some(d) => (d.abs() * c(DEFAULT_POSITION_SIGMA_PER_M)).max(c(MIN_POSITION_SIGMA_M)),
                _ => c(DEFAULT_POSITION_SIGMA_M),
            },
            Measure::ElevationCorrectionRad | Measure::WindageCorrectionRad => {
                c(DEFAULT_ANGLE_SIGMA_RAD)
            }
            Measure::DistanceM => c(DEFAULT_DISTANCE_SIGMA_M),
            Measure::SpeedMps => c(DEFAULT_SPEED_SIGMA_MPS),
            Measure::TimeS => c(DEFAULT_TIME_SIGMA_S),
            Measure::EnergyJ => self.value.abs() * c(DEFAULT_ENERGY_SIGMA_FRACTION),
            Measure::Mach => c(DEFAULT_MACH_SIGMA),
        }
    }

    /// The uncertainty in use: the given one, or the default.
    pub fn sigma(&self) -> R {
        self.sigma.unwrap_or_else(|| self.default_sigma())
    }
}

/// Which of two launch angles to look for when both reach a point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arc {
    /// The flatter, faster trajectory: the usual one. Elevation starts from
    /// the shot's own, normally zero.
    #[default]
    Low,
    /// The lobbed trajectory, steeper than the angle that gives the greatest
    /// height at the target. Flight times are long, so [`Shot::max_time_s`]
    /// may need raising.
    High,
}

/// A ballistics problem: what is known, and what is to be found.
///
/// The shot holds a value for every quantity. Each [`Unknown`] frees one of
/// them, and the solver chooses its value to fit the observations.
#[derive(Clone, Copy, Debug)]
pub struct Problem<'a, R> {
    /// The shot. Its values are the fixed quantities, and starting points for
    /// unknown ones.
    pub shot: Shot<'a, R>,
    /// If set, the air is worked out from this, replacing the shot's
    /// atmosphere, and its parts can be unknowns.
    pub weather: Option<Weather<R>>,
    /// The quantities to solve for, each at most once.
    pub unknowns: &'a [Unknown<R>],
    /// What was seen.
    pub observations: &'a [Observation<R>],
    /// Projectile mass, needed only for energy observations.
    pub mass_kg: Option<R>,
    /// Which arc to look for, where it matters.
    pub arc: Arc,
}

pub(crate) type Values<D> = [D; Quantity::COUNT];

/// Space for the parts of a shot that the solver has to rebuild.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Storage<D> {
    bands: [BcBand<D>; MAX_BC_BANDS],
    wind: [WindSegment<D>; MAX_WIND_SEGMENTS],
    wind_count: usize,
}

impl<D: Real> Storage<D> {
    pub(crate) fn new() -> Self {
        let z = D::zero();
        Self {
            bands: [BcBand {
                min_speed_mps: z,
                bc: BallisticCoefficient::from_kg_m2(z),
            }; MAX_BC_BANDS],
            wind: [WindSegment {
                until_m: z,
                tail_mps: z,
                up_mps: z,
                right_mps: z,
            }; MAX_WIND_SEGMENTS],
            wind_count: 0,
        }
    }
}

/// An event in another number type, for a flight. A crossing of an energy
/// becomes the crossing of the speed that gives it, which needs the mass.
pub(crate) fn lift_event<R: Real, D: Real + From<R>>(
    event: Event<R>,
    mass: Option<D>,
) -> Result<Event<D>, Error> {
    Ok(match event {
        Event::Highest(m) => Event::Highest(m),
        Event::Crossing(Measure::EnergyJ, e, d) => {
            let m = mass.ok_or(Error::InvalidInput("mass_kg"))?;
            let e = D::from(e).max(D::zero());
            Event::Crossing(Measure::SpeedMps, (D::from_f64(2.0) * e / m).sqrt(), d)
        }
        Event::Crossing(m, x, d) => Event::Crossing(m, D::from(x), d),
    })
}

impl<'a, R: Real> Problem<'a, R> {
    /// A problem with no unknowns or observations yet.
    pub fn new(shot: Shot<'a, R>) -> Self {
        Self {
            shot,
            weather: None,
            unknowns: &[],
            observations: &[],
            mass_kg: None,
            arc: Arc::Low,
        }
    }

    /// The problem's current value of a quantity, or why it has none.
    pub fn value(&self, quantity: Quantity) -> Result<R, Error> {
        let s = &self.shot;
        let weather = || self.weather.ok_or(Error::InvalidInput("weather"));
        let wind = |pick: fn(&WindSegment<R>) -> R| match s.wind {
            [] => Ok(R::zero()),
            [w] => Ok(pick(w)),
            _ => Err(Error::InvalidInput("wind")),
        };
        match quantity {
            Quantity::MuzzleVelocityMps => Ok(s.muzzle_velocity_mps),
            Quantity::BallisticCoefficientKgM2 => match s.drag {
                Drag::None => Err(Error::InvalidInput("ballistic coefficient")),
                Drag::Constant(_, bc) => Ok(bc.kg_m2()),
                Drag::Banded(_, bands) => bands
                    .first()
                    .map(|b| b.bc.kg_m2())
                    .ok_or(Error::InvalidInput("ballistic coefficient")),
            },
            Quantity::ElevationRad => Ok(s.elevation_rad),
            Quantity::AzimuthRad => Ok(s.azimuth_rad),
            Quantity::SightHeightM => Ok(s.sight_height_m),
            Quantity::LookAngleRad => Ok(s.look_angle_rad),
            Quantity::CrosswindMps => wind(|w| w.right_mps),
            Quantity::TailwindMps => wind(|w| w.tail_mps),
            Quantity::TemperatureK => Ok(weather()?.temperature_k),
            Quantity::StationPressurePa => Ok(weather()?.station_pressure_pa),
            Quantity::Humidity => Ok(weather()?.humidity),
        }
    }

    /// A measure at a point of the trajectory, with every quantity at the
    /// problem's current value: no solving, and no uncertainty.
    pub fn model(&self, at: Event<R>, measure: Measure) -> Result<R, Error> {
        let mut out = [R::zero()];
        let o = Observation::new(at, measure, R::zero());
        self.evaluate(&self.values(), &[o], &mut out)?;
        Ok(out[0])
    }

    /// Every quantity's value. Those the problem cannot have are NaN, and are
    /// never read.
    pub(crate) fn values(&self) -> Values<R> {
        let mut v = [R::from_f64(f64::NAN); Quantity::COUNT];
        for (q, slot) in ALL.iter().zip(v.iter_mut()) {
            if let Ok(x) = self.value(*q) {
                *slot = x;
            }
        }
        v
    }

    /// Fills `storage` with the parts of the shot for `values` that live in
    /// slices.
    pub(crate) fn fill<D: Real + From<R>>(
        &self,
        values: &Values<D>,
        storage: &mut Storage<D>,
    ) -> Result<(), Error> {
        if let Drag::Banded(_, bands) = self.shot.drag {
            if bands.len() > MAX_BC_BANDS {
                return Err(Error::InvalidInput("too many BC bands"));
            }
            let bc = values[Quantity::BallisticCoefficientKgM2.index()];
            let first = bands
                .first()
                .ok_or(Error::InvalidInput("ballistic coefficient"))?
                .bc
                .kg_m2();
            for (dst, b) in storage.bands.iter_mut().zip(bands) {
                dst.min_speed_mps = D::from(b.min_speed_mps);
                dst.bc = BallisticCoefficient::from_kg_m2(bc * D::from(b.bc.kg_m2() / first));
            }
        }
        let wind = self.shot.wind;
        if wind.len() > MAX_WIND_SEGMENTS {
            return Err(Error::InvalidInput("too many wind segments"));
        }
        for (dst, w) in storage.wind.iter_mut().zip(wind) {
            *dst = WindSegment {
                until_m: D::from(w.until_m),
                tail_mps: D::from(w.tail_mps),
                up_mps: D::from(w.up_mps),
                right_mps: D::from(w.right_mps),
            };
        }
        storage.wind_count = wind.len();
        // With at most one segment, the wind comes from the quantities.
        if wind.len() <= 1 {
            let w = &mut storage.wind[0];
            if wind.is_empty() {
                w.until_m = D::from_f64(1e9);
            }
            w.tail_mps = values[Quantity::TailwindMps.index()];
            w.right_mps = values[Quantity::CrosswindMps.index()];
            storage.wind_count = 1;
        }
        Ok(())
    }

    /// The shot for `values`, using slices already in `storage`.
    pub(crate) fn assemble<'s, D: Real + From<R>>(
        &self,
        values: &Values<D>,
        storage: &'s Storage<D>,
    ) -> Result<Shot<'s, D>, Error>
    where
        'a: 's,
    {
        let v = |q: Quantity| values[q.index()];
        let s = &self.shot;
        let drag = match s.drag {
            Drag::None => Drag::None,
            Drag::Constant(table, _) => Drag::Constant(
                table,
                BallisticCoefficient::from_kg_m2(v(Quantity::BallisticCoefficientKgM2)),
            ),
            Drag::Banded(table, bands) => Drag::Banded(table, &storage.bands[..bands.len()]),
        };
        let atmosphere = match self.weather {
            Some(_) => Atmosphere::from_station_pressure(
                v(Quantity::StationPressurePa),
                v(Quantity::TemperatureK),
                v(Quantity::Humidity),
            )?,
            None => Atmosphere::from_density(
                D::from(s.atmosphere.density_kg_m3()),
                D::from(s.atmosphere.sound_speed_mps()),
            )?,
        };
        Ok(Shot {
            drag,
            muzzle_velocity_mps: v(Quantity::MuzzleVelocityMps),
            atmosphere,
            wind: &storage.wind[..storage.wind_count],
            sight_height_m: v(Quantity::SightHeightM),
            look_angle_rad: v(Quantity::LookAngleRad),
            elevation_rad: v(Quantity::ElevationRad),
            azimuth_rad: v(Quantity::AzimuthRad),
            gravity_mps2: D::from(s.gravity_mps2),
            step_m: D::from(s.step_m),
            max_time_s: D::from(s.max_time_s),
        })
    }

    /// Model values of `observations`, for the quantities in `values`.
    pub(crate) fn evaluate<D: Real + From<R>>(
        &self,
        values: &Values<D>,
        observations: &[Observation<R>],
        out: &mut [D],
    ) -> Result<(), Error> {
        let mut storage = Storage::new();
        self.fill(values, &mut storage)?;
        let shot = self.assemble(values, &storage)?;
        let mass = self.mass_kg.map(D::from);

        // Distances can all be found in one pass, nearest first.
        let mut order = [0u8; MAX_OBSERVATIONS];
        let mut count = 0;
        for (i, o) in observations.iter().enumerate() {
            if o.at.as_distance().is_some() {
                order[count] = i as u8;
                count += 1;
            }
        }
        let distance = |i: u8| {
            observations[i as usize]
                .at
                .as_distance()
                .unwrap_or(R::zero())
        };
        // Insertion sort: tiny, stable and needs no allocation.
        for i in 1..count {
            let mut j = i;
            while j > 0 && distance(order[j - 1]) > distance(order[j]) {
                order.swap(j - 1, j);
                j -= 1;
            }
        }
        if count > 0 {
            let mut flight = shot.fly()?;
            let mut last: Option<(R, Sample<D>)> = None;
            for &i in &order[..count] {
                let d = distance(i);
                let sample = match last {
                    Some((at, s)) if at == d => s,
                    _ => flight.advance_to(Event::distance(D::from(d)))?,
                };
                last = Some((d, sample));
                let o = &observations[i as usize];
                out[i as usize] = measure(&sample, o.measure, mass)?;
            }
        }
        // Everything else gets a flight of its own.
        for (i, o) in observations.iter().enumerate() {
            if o.at.as_distance().is_none() {
                let sample = shot.fly()?.advance_to(lift_event(o.at, mass)?)?;
                out[i] = measure(&sample, o.measure, mass)?;
            }
        }
        Ok(())
    }

    /// Checks everything the solver needs beyond what the shot checks itself.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let check = |ok: bool, name| {
            if ok {
                Ok(())
            } else {
                Err(Error::InvalidInput(name))
            }
        };
        let positive = |s: R| s.is_finite() && s > R::zero();
        check(self.unknowns.len() <= MAX_UNKNOWNS, "too many unknowns")?;
        check(
            self.observations.len() <= MAX_OBSERVATIONS,
            "too many observations",
        )?;
        for (i, u) in self.unknowns.iter().enumerate() {
            let name = u.quantity.name();
            self.value(u.quantity)?;
            check(
                self.unknowns[..i].iter().all(|o| o.quantity != u.quantity),
                "unknown listed twice",
            )?;
            for bound in [u.guess, u.lower, u.upper].into_iter().flatten() {
                check(bound.is_finite(), name)?;
            }
            if let (Some(lo), Some(hi)) = (u.lower, u.upper) {
                check(lo < hi, name)?;
            }
            if let Some((value, sigma)) = u.prior {
                check(value.is_finite() && positive(sigma), name)?;
            }
        }
        for o in self.observations {
            check(o.value.is_finite(), "observation value")?;
            check(positive(o.sigma()), "observation sigma")?;
            let energy_at = matches!(o.at, Event::Crossing(Measure::EnergyJ, ..));
            if o.measure == Measure::EnergyJ || energy_at {
                check(self.mass_kg.is_some_and(positive), "mass_kg")?;
            }
        }
        if let Some(w) = self.weather {
            w.atmosphere()?;
        }
        Ok(())
    }
}

/// Every quantity, in index order.
pub(crate) const ALL: [Quantity; Quantity::COUNT] = [
    Quantity::MuzzleVelocityMps,
    Quantity::BallisticCoefficientKgM2,
    Quantity::ElevationRad,
    Quantity::AzimuthRad,
    Quantity::SightHeightM,
    Quantity::LookAngleRad,
    Quantity::CrosswindMps,
    Quantity::TailwindMps,
    Quantity::TemperatureK,
    Quantity::StationPressurePa,
    Quantity::Humidity,
];

pub(crate) fn measure<D: Real>(
    s: &Sample<D>,
    measure: Measure,
    mass: Option<D>,
) -> Result<D, Error> {
    let muzzle = Error::InvalidInput("angle observed at the muzzle");
    Ok(match measure {
        Measure::HeightM => s.position_m.y,
        Measure::WindageM => s.position_m.z,
        Measure::RiseM => s.rise_m,
        Measure::ElevationCorrectionRad => s.elevation_correction_rad().ok_or(muzzle)?,
        Measure::WindageCorrectionRad => s.windage_correction_rad().ok_or(muzzle)?,
        Measure::DistanceM => s.position_m.x,
        Measure::SpeedMps => s.speed_mps(),
        Measure::TimeS => s.time_s,
        Measure::EnergyJ => s.energy_j(mass.ok_or(Error::InvalidInput("mass_kg"))?),
        Measure::Mach => s.mach,
    })
}
