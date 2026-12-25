// SPDX-License-Identifier: GPL-3.0-or-later
//! Describing a problem by what is known: a list of facts.
//!
//! A fact says that something, an input or a measure somewhere on the
//! trajectory, has a value, give or take a 1σ uncertainty; an uncertainty of
//! zero makes it exact. Every input no exact fact fixes is unknown.
//!
//! The limits and typical uncertainties are constants here.
use crate::atmosphere::station_pressure;
use crate::{
    Atmosphere, BallisticCoefficient, BcBand, Drag, Error, Event, Real, Sample, Shot, WindSegment,
};

/// Most shots in one problem: the first, and up to three that change some of
/// its inputs.
pub const MAX_SHOTS: usize = 4;
/// Most inputs that later shots change, counted over all of them.
pub const MAX_CHANGES: usize = 9;
/// Most unknowns in one problem: every quantity in the registry, and every
/// change.
pub const MAX_UNKNOWNS: usize = Quantity::COUNT + MAX_CHANGES;
/// Most facts about the trajectory in one problem.
pub const MAX_OBSERVATIONS: usize = 24;
/// Most facts in one problem: those about the trajectory, and one about each
/// unknown.
pub const MAX_FACTS: usize = MAX_OBSERVATIONS + MAX_UNKNOWNS;
/// An exact fact that is not an input is met to this fraction of its
/// typical uncertainty: far below anything measurable, yet still a number the
/// solver can weigh.
pub const EXACT_FRACTION: f64 = 1e-3;
/// Most wind segments in a shot that is being solved.
pub const MAX_WIND_SEGMENTS: usize = 8;
/// Most BC bands in a shot that is being solved.
pub const MAX_BC_BANDS: usize = 8;

/// Typical 1σ of an angle observation: 0.1 mil.
pub const DEFAULT_ANGLE_SIGMA_RAD: f64 = 1e-4;
/// Typical 1σ of a height or windage observation at a known distance, per
/// metre of distance: the same 0.1 mil, but never less than
/// [`MIN_POSITION_SIGMA_M`].
pub const DEFAULT_POSITION_SIGMA_PER_M: f64 = 1e-4;
/// Smallest typical 1σ of a height or windage at a known distance: 1 mm.
pub const MIN_POSITION_SIGMA_M: f64 = 1e-3;
/// Typical 1σ of a height or windage at an event whose distance is not known
/// in advance: 1 cm.
pub const DEFAULT_POSITION_SIGMA_M: f64 = 0.01;
/// Typical 1σ of a speed observation: 1 m/s, typical of a chronograph.
pub const DEFAULT_SPEED_SIGMA_MPS: f64 = 1.0;
/// Typical 1σ of a time observation: 1 ms.
pub const DEFAULT_TIME_SIGMA_S: f64 = 1e-3;
/// Typical 1σ of a distance observation: 1 m.
pub const DEFAULT_DISTANCE_SIGMA_M: f64 = 1.0;
/// Typical 1σ of an energy observation, as a fraction of its value: 1 %.
pub const DEFAULT_ENERGY_SIGMA_FRACTION: f64 = 0.01;
/// Typical 1σ of a Mach number observation: 0.01.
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
    /// Projectile mass. Needs [`Problem::mass_kg`]; it matters only for
    /// energies.
    MassKg,
    /// Altitude of the shooter above sea level. Needs
    /// [`Problem::altitude_m`]; it matters only for a
    /// [sea-level pressure](Derived::SeaLevelPressurePa).
    AltitudeM,
}

impl Quantity {
    /// Number of quantities.
    pub const COUNT: usize = 13;

    /// Every quantity, in registry order: the order of
    /// [`Problem::unknowns`].
    pub const ALL: [Quantity; Quantity::COUNT] = ALL;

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
            Quantity::MassKg => "mass_kg",
            Quantity::AltitudeM => "altitude_m",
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
            Quantity::MassKg => (1e-5, 100.0),
            Quantity::AltitudeM => (-1_000.0, 11_000.0),
        }
    }

    /// A typical 1σ: the scale of a meaningful change. An exact fact is met
    /// to [`EXACT_FRACTION`] of it.
    pub fn typical_sigma<R: Real>(self, value: R) -> R {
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
            Quantity::MassKg => value.abs() * c(0.02),
            Quantity::AltitudeM => c(100.0),
        }
    }

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

/// An input of one shot. The first shot, number 0, has every input; a later
/// shot shares them, except for the ones it [changes](Problem::changes), of
/// which it has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unknown {
    /// Which shot.
    pub shot: usize,
    /// Which input.
    pub quantity: Quantity,
}

/// Every input's value: those of the first shot, and of each change.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Point<D> {
    pub(crate) shared: Values<D>,
    pub(crate) changed: [D; MAX_CHANGES],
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

/// What a fact about the trajectory measures.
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

/// A function of the inputs that is not a measure of the trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Derived<R> {
    /// The part of the wind that blows from this direction, in radians
    /// clockwise from the target: from 0 it is a headwind, from π/2 a wind
    /// from the right. A wind of speed S from D is S from D and nothing from
    /// D + π/2, two facts that stay smooth even when S is zero.
    WindFromRad(R),
    /// Station pressure corrected to sea level, as in weather reports, using
    /// [`Quantity::AltitudeM`] and the standard atmosphere.
    SeaLevelPressurePa,
}

impl<R: Real> Derived<R> {
    fn value<D: Real + From<R>>(&self, values: &Values<D>) -> Result<D, Error> {
        let v = |q: Quantity| values[q.index()];
        Ok(match *self {
            Derived::WindFromRad(a) => {
                let a = D::from(a);
                -(v(Quantity::CrosswindMps) * a.sin() + v(Quantity::TailwindMps) * a.cos())
            }
            Derived::SeaLevelPressurePa => {
                let station = v(Quantity::StationPressurePa);
                station / station_pressure(D::from_f64(1.0), v(Quantity::AltitudeM))?
            }
        })
    }

    /// The inputs it depends on, which the problem must have.
    pub fn needs(&self) -> &'static [Quantity] {
        match self {
            Derived::WindFromRad(_) => &[Quantity::CrosswindMps, Quantity::TailwindMps],
            Derived::SeaLevelPressurePa => &[Quantity::StationPressurePa, Quantity::AltitudeM],
        }
    }
}

/// What a fact is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject<R> {
    /// An input of the problem.
    Input(Quantity),
    /// A function of the inputs.
    Derived(Derived<R>),
    /// A measure at one point of the trajectory.
    Measure(Measure, Event<R>),
}

/// Something known about a problem: its subject, in one shot, has `value`,
/// give or take `sigma` (1σ). A `sigma` of zero makes it exact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fact<R> {
    /// Which shot it is about: 0, the first, unless set with
    /// [`in_shot`](Self::in_shot).
    pub shot: usize,
    /// What it is about.
    pub subject: Subject<R>,
    /// The value, in the SI unit of the quantity or measure.
    pub value: R,
    /// Its 1σ uncertainty, in the same unit. Zero means exact.
    pub sigma: R,
}

impl<R: Real> Fact<R> {
    /// An input known to within `sigma`.
    pub fn input(quantity: Quantity, value: R, sigma: R) -> Self {
        Self {
            shot: 0,
            subject: Subject::Input(quantity),
            value,
            sigma,
        }
    }

    /// A function of inputs known to within `sigma`.
    pub fn derived(derived: Derived<R>, value: R, sigma: R) -> Self {
        Self {
            shot: 0,
            subject: Subject::Derived(derived),
            value,
            sigma,
        }
    }

    /// An input known exactly.
    pub fn exact(quantity: Quantity, value: R) -> Self {
        Self::input(quantity, value, R::zero())
    }

    /// A measure at a point of the trajectory, with its
    /// [typical uncertainty](Self::typical_sigma).
    pub fn measure(at: Event<R>, measure: Measure, value: R) -> Self {
        let mut fact = Self {
            shot: 0,
            subject: Subject::Measure(measure, at),
            value,
            sigma: R::zero(),
        };
        fact.sigma = fact.typical_sigma();
        fact
    }

    /// Sets the 1σ uncertainty.
    pub fn with_sigma(mut self, sigma: R) -> Self {
        self.sigma = sigma;
        self
    }

    /// A typical uncertainty for a measured value of this kind, for callers
    /// that have none to give, and the scale on which exact facts are met:
    /// 0.1 mil for angles; the same angle times the distance for heights and
    /// windage at a distance (at least 1 mm), or 1 cm at other places; 1 m/s,
    /// 1 ms, 1 m, 1 % of an energy, 0.01 of a Mach number. For an input, or a
    /// function of inputs, [`Quantity::typical_sigma`]. The constants are in
    /// this module.
    pub fn typical_sigma(&self) -> R {
        let c = R::from_f64;
        let (measure, at) = match self.subject {
            Subject::Input(q) => return q.typical_sigma(self.value),
            Subject::Derived(Derived::WindFromRad(_)) => {
                return Quantity::CrosswindMps.typical_sigma(self.value);
            }
            Subject::Derived(Derived::SeaLevelPressurePa) => {
                return Quantity::StationPressurePa.typical_sigma(self.value);
            }
            Subject::Measure(m, at) => (m, at),
        };
        match measure {
            Measure::HeightM | Measure::WindageM | Measure::RiseM => match at.as_distance() {
                Some(d) => (d.abs() * c(DEFAULT_POSITION_SIGMA_PER_M)).max(c(MIN_POSITION_SIGMA_M)),
                None => c(DEFAULT_POSITION_SIGMA_M),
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

    /// The same fact about another shot.
    pub fn in_shot(self, shot: usize) -> Self {
        Self { shot, ..self }
    }

    /// The uncertainty the solver weighs it by: its own, or for an exact fact,
    /// [`EXACT_FRACTION`] of the typical one.
    pub fn weight_sigma(&self) -> R {
        if self.sigma > R::zero() {
            self.sigma
        } else {
            self.typical_sigma() * R::from_f64(EXACT_FRACTION)
        }
    }

    /// Whether this is an exact fact about an input, which fixes it.
    pub fn fixes(&self) -> Option<Quantity> {
        match self.subject {
            Subject::Input(q) if self.sigma == R::zero() => Some(q),
            _ => None,
        }
    }

    pub(crate) fn place(&self) -> Option<(Measure, Event<R>)> {
        match self.subject {
            Subject::Measure(m, at) => Some((m, at)),
            Subject::Input(_) | Subject::Derived(_) => None,
        }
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

/// A ballistics problem: a model and the facts known about it.
///
/// The shot holds a value for every input. An exact fact about an input
/// fixes it at the fact's value; every other input is unknown, and the
/// shot's value is only where the search starts.
#[derive(Clone, Copy, Debug)]
pub struct Problem<'a, R> {
    /// The shot. Its values are starting points for the unknowns.
    pub shot: Shot<'a, R>,
    /// If set, the air is worked out from this, replacing the shot's
    /// atmosphere, and its parts can be unknowns.
    pub weather: Option<Weather<R>>,
    /// What is known.
    pub facts: &'a [Fact<R>],
    /// Inputs that later shots change: each gets a value of its own in that
    /// shot, and the shot shares every other input with the first. Shots are
    /// numbered from 1, up to [`MAX_SHOTS`] - 1.
    pub changes: &'a [Unknown],
    /// Projectile mass, needed only for energies. Without it, the problem
    /// has no [`Quantity::MassKg`].
    pub mass_kg: Option<R>,
    /// Altitude above sea level, needed only for a
    /// [sea-level pressure](Derived::SeaLevelPressurePa). Without it, the
    /// problem has no [`Quantity::AltitudeM`].
    pub altitude_m: Option<R>,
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
    /// A problem with no facts yet.
    pub fn new(shot: Shot<'a, R>) -> Self {
        Self {
            shot,
            weather: None,
            facts: &[],
            changes: &[],
            mass_kg: None,
            altitude_m: None,
            arc: Arc::Low,
        }
    }

    /// An exact fact for each input the problem has, at the shot's value,
    /// leaving out `except`: the quick way to say that everything else is as
    /// in the shot.
    pub fn shot_facts<'e>(&'e self, except: &'e [Quantity]) -> impl Iterator<Item = Fact<R>> + 'e {
        ALL.into_iter()
            .filter(|q| !except.contains(q))
            .filter_map(|q| self.value(q).ok().map(|v| Fact::exact(q, v)))
    }

    /// The unknown that an input of `shot` is: that shot's own, if it
    /// changes it, or else the first shot's.
    pub fn owner(&self, shot: usize, quantity: Quantity) -> Unknown {
        let own = Unknown { shot, quantity };
        if shot > 0 && self.changes.contains(&own) {
            own
        } else {
            Unknown { shot: 0, quantity }
        }
    }

    /// The unknown a fact about an input is about.
    pub(crate) fn about(&self, f: &Fact<R>) -> Option<Unknown> {
        match f.subject {
            Subject::Input(q) => Some(self.owner(f.shot, q)),
            _ => None,
        }
    }

    /// The unknown an exact fact fixes, if it fixes one.
    pub(crate) fn fixed_by(&self, f: &Fact<R>) -> Option<Unknown> {
        f.fixes().map(|q| self.owner(f.shot, q))
    }

    /// Number of shots: one more than the highest any change or fact names.
    pub fn shot_count(&self) -> usize {
        let changed = self.changes.iter().map(|c| c.shot);
        let told = self.facts.iter().map(|f| f.shot);
        changed.chain(told).max().unwrap_or(0) + 1
    }

    /// The inputs no exact fact fixes, and how many: the first shot's in
    /// registry order, then the changes in order.
    pub fn unknowns(&self) -> ([Unknown; MAX_UNKNOWNS], usize) {
        let mut out = [Unknown {
            shot: 0,
            quantity: Quantity::MuzzleVelocityMps,
        }; MAX_UNKNOWNS];
        let mut n = 0;
        let shared = ALL
            .into_iter()
            .filter(|&q| self.value(q).is_ok())
            .map(|quantity| Unknown { shot: 0, quantity });
        for u in shared.chain(self.changes.iter().copied()) {
            if n < MAX_UNKNOWNS && !self.facts.iter().any(|f| self.fixed_by(f) == Some(u)) {
                out[n] = u;
                n += 1;
            }
        }
        (out, n)
    }

    /// Where the search starts for each input: the first exact fact about
    /// it, then the first other fact, then the shot's value. Inputs the
    /// problem cannot have are NaN, and are never read.
    pub(crate) fn start_point(&self) -> Point<R> {
        let shared = self.values();
        let mut point = Point {
            shared,
            changed: [R::zero(); MAX_CHANGES],
        };
        for (i, c) in self.changes.iter().take(MAX_CHANGES).enumerate() {
            point.changed[i] = shared[c.quantity.index()];
        }
        let unknowns = ALL
            .into_iter()
            .map(|quantity| Unknown { shot: 0, quantity })
            .chain(self.changes.iter().copied());
        for u in unknowns {
            let about = |exact: bool| {
                self.facts
                    .iter()
                    .find(|f| self.about(f) == Some(u) && (f.sigma == R::zero()) == exact)
            };
            if let Some(f) = about(true).or(about(false)) {
                self.set(&mut point, u, f.value);
            }
        }
        point
    }

    /// The value of an unknown at a point.
    pub(crate) fn get<D: Copy>(&self, point: &Point<D>, u: Unknown) -> D {
        match self.changes.iter().position(|&c| c == u) {
            Some(i) if u.shot > 0 => point.changed[i],
            _ => point.shared[u.quantity.index()],
        }
    }

    /// Sets the value of an unknown at a point.
    pub(crate) fn set<D: Copy>(&self, point: &mut Point<D>, u: Unknown, v: D) {
        match self.changes.iter().position(|&c| c == u) {
            Some(i) if u.shot > 0 => point.changed[i] = v,
            _ => point.shared[u.quantity.index()] = v,
        }
    }

    /// Every input's value in one shot.
    pub(crate) fn shot_values<D: Copy>(&self, point: &Point<D>, shot: usize) -> Values<D> {
        let mut v = point.shared;
        for (i, c) in self.changes.iter().take(MAX_CHANGES).enumerate() {
            if c.shot == shot {
                v[c.quantity.index()] = point.changed[i];
            }
        }
        v
    }

    /// The problem's own value of a quantity, from the shot, or why it has
    /// none.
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
            Quantity::MassKg => self.mass_kg.ok_or(Error::InvalidInput("mass_kg")),
            Quantity::AltitudeM => self.altitude_m.ok_or(Error::InvalidInput("altitude_m")),
        }
    }

    /// A measure at a point of the trajectory, with every quantity at the
    /// problem's current value: no solving, and no uncertainty.
    pub fn model(&self, at: Event<R>, measure: Measure) -> Result<R, Error> {
        let mut out = [R::zero()];
        let f = Fact::measure(at, measure, R::zero());
        self.evaluate(&self.start_point(), &[f], &mut out)?;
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

    /// Model values of the subjects of `facts`, for the inputs at `point`.
    pub(crate) fn evaluate<D: Real + From<R>>(
        &self,
        point: &Point<D>,
        facts: &[Fact<R>],
        out: &mut [D],
    ) -> Result<(), Error> {
        for shot in 0..MAX_SHOTS {
            if facts.iter().any(|f| f.shot == shot) {
                let values = self.shot_values(point, shot);
                self.evaluate_shot(&values, shot, facts, out)?;
            }
        }
        Ok(())
    }

    /// [`evaluate`](Self::evaluate) for the facts about one shot, whose
    /// inputs are `values`.
    fn evaluate_shot<D: Real + From<R>>(
        &self,
        values: &Values<D>,
        shot: usize,
        facts: &[Fact<R>],
        out: &mut [D],
    ) -> Result<(), Error> {
        let mut storage = Storage::new();
        self.fill(values, &mut storage)?;
        let shot_model = self.assemble(values, &storage)?;
        let mass = self.mass(values);
        let here = |f: &Fact<R>| f.shot == shot;

        let at_distance = |f: &Fact<R>| f.place().and_then(|(_, at)| at.as_distance());
        // Distances can all be found in one pass, nearest first.
        let mut order = [0u8; MAX_FACTS];
        let mut count = 0;
        for (i, f) in facts.iter().enumerate().filter(|(_, f)| here(f)) {
            match f.subject {
                Subject::Input(q) => out[i] = values[q.index()],
                Subject::Derived(d) => out[i] = d.value(values)?,
                Subject::Measure(..) if at_distance(f).is_some() => {
                    order[count] = i as u8;
                    count += 1;
                }
                Subject::Measure(..) => {}
            }
        }
        let distance = |i: u8| at_distance(&facts[i as usize]).unwrap_or(R::zero());
        // Insertion sort: tiny, stable and needs no allocation.
        for i in 1..count {
            let mut j = i;
            while j > 0 && distance(order[j - 1]) > distance(order[j]) {
                order.swap(j - 1, j);
                j -= 1;
            }
        }
        if count > 0 {
            let mut flight = shot_model.fly()?;
            let mut last: Option<(R, Sample<D>)> = None;
            for &i in &order[..count] {
                let d = distance(i);
                let sample = match last {
                    Some((at, s)) if at == d => s,
                    _ => flight.advance_to(Event::distance(D::from(d)))?,
                };
                last = Some((d, sample));
                let (m, _) = facts[i as usize]
                    .place()
                    .expect("only measures are ordered");
                out[i as usize] = measure(&sample, m, mass)?;
            }
        }
        // Every other place gets a flight of its own.
        for (i, f) in facts.iter().enumerate().filter(|(_, f)| here(f)) {
            if let Some((m, at)) = f.place()
                && at.as_distance().is_none()
            {
                let sample = shot_model.fly()?.advance_to(lift_event(at, mass)?)?;
                out[i] = measure(&sample, m, mass)?;
            }
        }
        Ok(())
    }

    /// The mass among `values`, if the problem has one.
    pub(crate) fn mass<D: Real>(&self, values: &Values<D>) -> Option<D> {
        self.mass_kg.map(|_| values[Quantity::MassKg.index()])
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
        check(self.facts.len() <= MAX_FACTS, "too many facts")?;
        check(
            self.facts.iter().filter(|f| f.place().is_some()).count() <= MAX_OBSERVATIONS,
            "too many facts about the trajectory",
        )?;
        for f in self.facts {
            let name = match f.subject {
                Subject::Input(q) => {
                    self.value(q)?;
                    q.name()
                }
                Subject::Derived(d) => {
                    for &q in d.needs() {
                        self.value(q)?;
                    }
                    "fact"
                }
                Subject::Measure(m, at) => {
                    let energy_at = matches!(at, Event::Crossing(Measure::EnergyJ, ..));
                    if m == Measure::EnergyJ || energy_at {
                        self.value(Quantity::MassKg)?;
                    }
                    "fact"
                }
            };
            check(f.value.is_finite(), name)?;
            check(f.sigma.is_finite() && f.sigma >= R::zero(), name)?;
            check(positive(f.weight_sigma()), name)?;
        }
        check(self.mass_kg.is_none_or(positive), "mass_kg")?;
        check(self.changes.len() <= MAX_CHANGES, "too many changes")?;
        for (i, c) in self.changes.iter().enumerate() {
            check((1..MAX_SHOTS).contains(&c.shot), "shot")?;
            check(!self.changes[..i].contains(c), "the same change twice")?;
            self.value(c.quantity)?;
        }
        check(self.facts.iter().all(|f| f.shot < MAX_SHOTS), "shot")?;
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
    Quantity::MassKg,
    Quantity::AltitudeM,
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
