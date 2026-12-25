// SPDX-License-Identifier: GPL-3.0-or-later
//! Turning merged facts into a problem for the solver.
//!
//! Every given value becomes a fact: exact, or with its uncertainty. Every
//! observation becomes a fact about the trajectory. Each quantity no exact
//! fact fixes is unknown, and needs somewhere to start; the starting values
//! here are never data.
use crate::input::{At, DragModel, Entry, Key, Observed, Source, Spec, polar_wind};
use backsight_core::{
    BallisticCoefficient, Derived, Drag, Event, Fact, G1, G7, Measure, Problem, Quantity, Shot,
    Subject, Unknown, Weather, WindSegment,
};

pub const QUANTITIES: [Quantity; Quantity::COUNT] = Quantity::ALL;

/// Where a quantity starts when it is unknown.
fn start(q: Quantity, drag: DragModel) -> f64 {
    match q {
        Quantity::MuzzleVelocityMps => 800.0,
        Quantity::BallisticCoefficientKgM2 => match drag {
            DragModel::G1 => 0.45 * 703.069_58,
            DragModel::G7 => 0.25 * 703.069_58,
        },
        Quantity::SightHeightM => 0.04,
        Quantity::MassKg => 0.01,
        Quantity::TemperatureK => 288.15,
        Quantity::StationPressurePa => 101_325.0,
        Quantity::Humidity => 0.5,
        _ => 0.0,
    }
}

/// A plain name for a quantity.
pub fn name_of(q: Quantity) -> &'static str {
    match q {
        Quantity::MuzzleVelocityMps => "muzzle velocity",
        Quantity::BallisticCoefficientKgM2 => "BC",
        Quantity::ElevationRad => "elevation",
        Quantity::AzimuthRad => "azimuth",
        Quantity::SightHeightM => "sight height",
        Quantity::LookAngleRad => "look angle",
        Quantity::CrosswindMps => "crosswind",
        Quantity::TailwindMps => "head/tailwind",
        Quantity::TemperatureK => "temperature",
        Quantity::StationPressurePa => "station pressure",
        Quantity::Humidity => "humidity",
        Quantity::MassKg => "mass",
        Quantity::AltitudeM => "altitude",
        _ => "?",
    }
}

/// A given value: the fact it states, and how it was written.
#[derive(Clone, Debug)]
pub struct Given {
    pub fact: Fact<f64>,
    /// The quantity whose unit it is shown in.
    pub quantity: Quantity,
    /// What it is called in reports.
    pub name: &'static str,
    /// No uncertainty was given, so it has the default one.
    pub default_sigma: bool,
    pub text: String,
    pub source: Source,
}

impl Given {
    pub fn value(&self) -> f64 {
        self.fact.value
    }
}
/// What a fact about the trajectory is, for reports.
#[derive(Clone, Debug)]
pub struct Label {
    pub observed: Observed,
    pub at: At,
    pub zero: bool,
    /// No uncertainty was given, so the fact has the typical one.
    pub default_sigma: bool,
    /// The fact as the user wrote it.
    pub text: String,
    pub source: Source,
}

/// A problem ready for the solver, owning everything it borrows.
#[derive(Clone)]
pub struct Built {
    pub drag: DragModel,
    /// Whether the drag model was given, rather than assumed for `check`.
    pub drag_given: bool,
    pub given: Vec<Given>,
    /// Every fact: first those about the trajectory, one for each label,
    /// then one for each given value, in the same order.
    pub facts: Vec<Fact<f64>>,
    pub labels: Vec<Label>,
    /// Whether a mass is given, so that energies are worth showing.
    pub mass_given: bool,
    pub notes: Vec<String>,
    /// The inputs that shots after the first change.
    pub changes: Vec<Unknown>,
    /// What each shot is called: empty for the first.
    pub shot_names: Vec<String>,
    values: [f64; Quantity::COUNT],
    wind: Vec<WindSegment<f64>>,
    step_m: Option<f64>,
    max_time_s: Option<f64>,
}

/// The 1σ a value given without one gets: what is typical of how it is
/// measured or known. Write `+-0` to make a value exact.
pub fn default_sigma(key: Key, si: f64) -> f64 {
    match key {
        Key::Velocity => 0.01 * si.abs(),
        Key::Bc => 0.05 * si.abs(),
        Key::Mass => 0.005 * si.abs(),
        Key::SightHeight => 0.001,
        Key::Elevation | Key::Azimuth => 1e-4,
        Key::LookAngle => 0.5f64.to_radians(),
        Key::WindSpeed | Key::WindFromRight | Key::WindHead => 1.0,
        Key::WindFrom => 30f64.to_radians(),
        Key::Temperature => 1.0,
        Key::StationPressure | Key::SeaLevelPressure => 100.0,
        Key::Humidity => 0.1,
        Key::Altitude => 10.0,
        Key::Zero | Key::Drag | Key::Step | Key::MaxTime => 0.0,
    }
}

fn entry_given(
    subject: Subject<f64>,
    quantity: Quantity,
    e: &Entry,
    value: f64,
    sigma: Option<f64>,
    default: f64,
) -> Given {
    Given {
        fact: Fact {
            shot: 0,
            subject,
            value,
            sigma: sigma.unwrap_or(default),
        },
        quantity,
        name: name_of(quantity),
        default_sigma: sigma.is_none(),
        text: e.text.clone(),
        source: e.source.clone(),
    }
}

/// The facts given about a quantity, if any, and where it starts when it is
/// unknown: a value given another way, such as a wind given by speed and
/// direction, is worked out from them.
fn given(spec: &Spec, q: Quantity) -> Result<(Vec<Given>, Option<f64>), String> {
    let g = &spec.given;
    let direct = |key: Key, sign: f64| {
        g.get(&key).map(|e| {
            let v = e.number();
            let sigma = v.sigma.map(f64::abs);
            let default = default_sigma(key, v.si);
            let given = entry_given(Subject::Input(q), q, e, sign * v.si, sigma, default);
            (vec![given], Some(sign * v.si))
        })
    };
    let none = (Vec::new(), None);
    Ok(match q {
        Quantity::MuzzleVelocityMps => direct(Key::Velocity, 1.0).unwrap_or(none),
        Quantity::BallisticCoefficientKgM2 => direct(Key::Bc, 1.0).unwrap_or(none),
        Quantity::ElevationRad => direct(Key::Elevation, 1.0).unwrap_or(none),
        Quantity::AzimuthRad => direct(Key::Azimuth, 1.0).unwrap_or(none),
        Quantity::SightHeightM => direct(Key::SightHeight, 1.0).unwrap_or(none),
        Quantity::LookAngleRad => direct(Key::LookAngle, 1.0).unwrap_or(none),
        Quantity::TemperatureK => direct(Key::Temperature, 1.0).unwrap_or(none),
        Quantity::Humidity => direct(Key::Humidity, 1.0).unwrap_or(none),
        Quantity::MassKg => direct(Key::Mass, 1.0).unwrap_or(none),
        // The altitude matters only through a sea-level pressure.
        Quantity::AltitudeM if g.contains_key(&Key::SeaLevelPressure) => {
            direct(Key::Altitude, 1.0).unwrap_or(none)
        }
        // The solver's crosswind blows towards the right, and its tailwind
        // towards the target: the opposite of "from".
        Quantity::CrosswindMps => match direct(Key::WindFromRight, -1.0) {
            Some(x) => x,
            None => polar_given(g)?.map_or(none, |(start, _, facts)| (facts, Some(start))),
        },
        Quantity::TailwindMps => match direct(Key::WindHead, -1.0) {
            Some(x) => x,
            None => polar_given(g)?.map_or(none, |(_, start, _)| (Vec::new(), Some(start))),
        },
        Quantity::StationPressurePa => match direct(Key::StationPressure, 1.0) {
            Some(x) => x,
            None => match g.get(&Key::SeaLevelPressure) {
                None => none,
                Some(e) => {
                    let alt = g.get(&Key::Altitude).ok_or_else(|| {
                        format!(
                            "{}: weather.sea_level_pressure needs weather.altitude",
                            e.source
                        )
                    })?;
                    let v = e.number();
                    let station =
                        Weather::from_sea_level_pressure(v.si, alt.number().si, 288.15, 0.0)
                            .map_err(|err| format!("{}: {err}", alt.source))?
                            .station_pressure_pa;
                    let mut fact = entry_given(
                        Subject::Derived(Derived::SeaLevelPressurePa),
                        q,
                        e,
                        v.si,
                        v.sigma,
                        default_sigma(Key::SeaLevelPressure, v.si),
                    );
                    fact.name = "sea-level pressure";
                    (vec![fact], Some(station))
                }
            },
        },
        _ => none,
    })
}

/// A wind given by speed and direction: where the crosswind and tailwind
/// start, and two facts: the speed from that direction, and no wind across
/// it. Unlike a speed and an angle, both are smooth in the crosswind and
/// tailwind, even when there is no wind. The uncertainty of the direction
/// becomes one of the wind across it.
fn polar_given(
    g: &std::collections::BTreeMap<Key, Entry>,
) -> Result<Option<(f64, f64, Vec<Given>)>, String> {
    if !g.contains_key(&Key::WindSpeed) && !g.contains_key(&Key::WindFrom) {
        return Ok(None);
    }
    let (speed, dir) = polar_wind(g)?;
    let e = &g[&Key::WindSpeed];
    let text = format!("{} from {}", e.text, g[&Key::WindFrom].text);
    let speed_sigma = speed.sigma.map(f64::abs);
    let dir_sigma = dir
        .sigma
        .unwrap_or_else(|| default_sigma(Key::WindFrom, dir.si));
    let part = |angle: f64, value: f64, sigma: Option<f64>, default: f64, name: &'static str| {
        let mut out = entry_given(
            Subject::Derived(Derived::WindFromRad(angle)),
            Quantity::CrosswindMps,
            e,
            value,
            sigma,
            default,
        );
        out.name = name;
        out.text = text.clone();
        out
    };
    let across = speed.si.abs() * dir_sigma;
    let (s, d) = (speed.si, dir.si);
    Ok(Some((
        -s * d.sin(),
        -s * d.cos(),
        vec![
            part(d, s, speed_sigma, default_sigma(Key::WindSpeed, s), "wind"),
            part(
                d + std::f64::consts::FRAC_PI_2,
                0.0,
                dir.sigma.map(|_| across),
                across,
                "wind across that",
            ),
        ],
    )))
}

/// The solver's event for a point on the trajectory.
pub fn event(at: At) -> Event<f64> {
    match at {
        At::DistanceM(d, _) => Event::distance(d),
        At::TimeS(t, _) => Event::time(t),
        At::Highest => Event::max_ordinate(),
        At::Apex => Event::apex(),
        At::NearZero => Event::near_zero(),
        At::FarZero => Event::far_zero(),
        At::Mach(m) => Event::mach_below(m),
        At::RisingTo(h, _) => Event::rising_to(h),
        At::FallingTo(h, _) => Event::falling_to(h),
        At::Crossing(c) => Event::Crossing(measure(c.observed), c.value, c.direction),
    }
}

/// The solver's measure for what was observed.
pub fn measure(o: Observed) -> Measure {
    match o {
        Observed::Elevation => Measure::ElevationCorrectionRad,
        Observed::Windage => Measure::WindageCorrectionRad,
        Observed::Height => Measure::HeightM,
        Observed::Right => Measure::WindageM,
        Observed::Velocity => Measure::SpeedMps,
        Observed::Time => Measure::TimeS,
        Observed::Energy => Measure::EnergyJ,
        Observed::Distance => Measure::DistanceM,
        Observed::Mach => Measure::Mach,
    }
}

pub fn build(spec: &Spec) -> Result<Built, String> {
    if !spec.given.contains_key(&Key::Drag) {
        return Err("load.drag is not given: say G1 or G7".into());
    }
    build_for_check(spec)
}

/// The values the core accepts for a key, in SI: (lowest, highest, whether
/// the lowest itself is allowed). `None` for keys that are not numbers.
pub fn limits(key: Key) -> Option<(f64, f64, bool)> {
    let range = |q: Quantity| {
        let (lo, hi) = q.valid_range();
        Some((lo, hi, true))
    };
    match key {
        Key::Velocity => range(Quantity::MuzzleVelocityMps),
        Key::Bc => range(Quantity::BallisticCoefficientKgM2),
        Key::Elevation => range(Quantity::ElevationRad),
        Key::Azimuth => range(Quantity::AzimuthRad),
        Key::LookAngle => range(Quantity::LookAngleRad),
        Key::SightHeight => range(Quantity::SightHeightM),
        Key::Temperature => range(Quantity::TemperatureK),
        Key::StationPressure | Key::SeaLevelPressure => range(Quantity::StationPressurePa),
        Key::Humidity => range(Quantity::Humidity),
        Key::WindFromRight | Key::WindHead => range(Quantity::CrosswindMps),
        Key::WindSpeed => Some((0.0, Quantity::CrosswindMps.valid_range().1, true)),
        // The core's own limits on the shot and the air.
        Key::Altitude => Some((-1_000.0, 11_000.0, true)),
        Key::Step => Some((0.01, 50.0, true)),
        Key::MaxTime => Some((0.0, 300.0, false)),
        Key::Zero | Key::Mass => Some((0.0, f64::INFINITY, false)),
        Key::Drag | Key::WindFrom => None,
    }
}

/// A limit in the unit a value was written in, to five significant figures.
fn limit_in(si: f64, unit: &str) -> String {
    let v = crate::units::to_unit(si, unit);
    let places = if v == 0.0 {
        0
    } else {
        (4 - v.abs().log10().floor() as i32).clamp(0, 6)
    };
    let scale = 10f64.powi(places);
    format!(
        "{} {unit}",
        crate::units::plain((v * scale).round() / scale)
    )
}

/// Refuses any given value outside what the core accepts, naming the key,
/// where it was given and the range allowed, in the units it was written in.
pub fn check_limits(spec: &Spec) -> Result<(), String> {
    for (key, e) in &spec.given {
        let (Some((lo, hi, lo_ok)), crate::input::Parsed::Number(v)) = (limits(*key), &e.value)
        else {
            continue;
        };
        let inside = v.si <= hi && (v.si > lo || (lo_ok && v.si == lo));
        if inside {
            continue;
        }
        // The unit as written: "kPa" rather than the "kpa" it is found by.
        let main = e.text.split("+-").next().unwrap_or(&e.text);
        let written = crate::units::number_and_unit(main.split('±').next().unwrap_or(main))
            .map_or("", |(_, u)| u);
        let unit = match (written, key) {
            ("", Key::Bc) => "lb/in2",
            ("", _) => "%",
            (u, _) => u,
        };
        let allowed = match (lo_ok, hi.is_finite()) {
            (_, false) => format!("above {}", limit_in(lo, unit)),
            (true, true) => format!("from {} to {}", limit_in(lo, unit), limit_in(hi, unit)),
            (false, true) => format!(
                "above {} and at most {}",
                limit_in(lo, unit),
                limit_in(hi, unit)
            ),
        };
        return Err(format!(
            "{} = \"{}\" ({}) is out of range: it must be {allowed}",
            key.path(),
            e.text,
            e.source
        ));
    }
    Ok(())
}

/// Refuses observations the core cannot use, saying which and why.
fn check_observations(spec: &Spec, count: usize) -> Result<(), String> {
    use backsight_core::problem::MAX_OBSERVATIONS;
    for o in &spec.observations {
        let what = format!(
            "{} at {}",
            o.observed.name(),
            crate::report::describe_at(o.at)
        );
        match o.at {
            At::DistanceM(d, _)
                if d <= 0.0 && matches!(o.observed, Observed::Elevation | Observed::Windage) =>
            {
                return Err(format!(
                    "{} ({}): an angle is not defined at the muzzle; observe a height there, \
                     or an angle farther out",
                    what, o.source
                ));
            }
            _ => {}
        }
    }
    if count > MAX_OBSERVATIONS {
        return Err(format!(
            "{count} observations, more than the limit of {MAX_OBSERVATIONS} \
             (a zero counts as two: height and windage)"
        ));
    }
    Ok(())
}

/// The inputs each shot after the first changes, refusing what a shot
/// cannot change.
fn shot_changes(spec: &Spec) -> Result<Vec<Unknown>, String> {
    use backsight_core::problem::{MAX_CHANGES, MAX_SHOTS};
    if spec.shots.len() >= MAX_SHOTS {
        return Err(format!(
            "{} shots, more than the limit of {} besides the first (an input asked for \
             where a condition holds counts as one)",
            spec.shots.len(),
            MAX_SHOTS - 1
        ));
    }
    let mut changes = Vec::new();
    for (i, s) in spec.shots.iter().enumerate() {
        for &key in &s.changes {
            let Some((quantity, _)) = crate::ask::key_quantity(key) else {
                return Err(format!(
                    "shot {} ({}): a shot cannot change {}; it can change {}",
                    s.name,
                    s.source,
                    key.path(),
                    crate::ask::askable()
                ));
            };
            changes.push(Unknown {
                shot: i + 1,
                quantity,
            });
        }
    }
    if changes.len() > MAX_CHANGES {
        return Err(format!(
            "shots change {} inputs, more than the limit of {MAX_CHANGES}",
            changes.len()
        ));
    }
    Ok(changes)
}

/// Builds even without a drag model, assuming G7, so that `check` can say
/// what else is given and missing. [`Built::drag_given`] says which.
pub fn build_for_check(spec: &Spec) -> Result<Built, String> {
    check_limits(spec)?;
    let (drag, drag_given) = match spec.given.get(&Key::Drag) {
        Some(Entry {
            value: crate::input::Parsed::Drag(d),
            ..
        }) => (*d, true),
        _ => (DragModel::G7, false),
    };
    let mut values = [0.0; Quantity::COUNT];
    let mut given_list = Vec::new();
    let mut inputs = Vec::new();
    for (i, q) in QUANTITIES.into_iter().enumerate() {
        let (facts, from) = given(spec, q)?;
        values[i] = from.unwrap_or_else(|| start(q, drag));
        inputs.extend(facts.iter().map(|g| g.fact));
        given_list.extend(facts);
    }

    // Elevation starts where it would be for a 100 m zero, so that events
    // such as the highest point exist from the first calculation.
    if given(spec, Quantity::ElevationRad)?.1.is_none() {
        let v = |q: Quantity| values[q as usize];
        let time = 100.0 / v(Quantity::MuzzleVelocityMps).max(100.0);
        values[Quantity::ElevationRad as usize] =
            (v(Quantity::SightHeightM) + 0.5 * 9.806_65 * time * time) / 100.0;
    }

    let mut notes = Vec::new();
    if spec.given.contains_key(&Key::Altitude) && !spec.given.contains_key(&Key::SeaLevelPressure) {
        notes.push(
            "note        weather.altitude is used only with weather.sea_level_pressure".into(),
        );
    }

    let mut observations: Vec<Fact<f64>> = Vec::new();
    let mut labels = Vec::new();
    if let Some(zero) = spec.given.get(&Key::Zero) {
        let d = zero.number().si;
        for (measure, observed, dropped) in [
            (Measure::HeightM, Observed::Height, spec.drop_zero_height),
            (Measure::WindageM, Observed::Right, spec.drop_zero_windage),
        ] {
            if dropped {
                continue;
            }
            observations.push(Fact::measure(Event::distance(d), measure, 0.0));
            labels.push(Label {
                observed,
                at: At::DistanceM(d, crate::units::unit_of(&zero.text).unwrap_or("m")),
                zero: true,
                default_sigma: true,
                text: format!("{} = \"{}\"", Key::Zero.path(), zero.text),
                source: zero.source.clone(),
            });
        }
    }
    for o in &spec.observations {
        let mut obs = Fact::measure(event(o.at), measure(o.observed), o.value.si).in_shot(o.shot);
        if let Some(sigma) = o.value.sigma {
            obs.sigma = sigma;
        }
        observations.push(obs);
        labels.push(Label {
            observed: o.observed,
            at: o.at,
            zero: false,
            default_sigma: o.value.sigma.is_none(),
            text: format!("\"{}\"", o.text),
            source: o.source.clone(),
        });
    }

    check_observations(spec, observations.len())?;
    let changes = shot_changes(spec)?;
    let cross = values[Quantity::CrosswindMps as usize];
    let tail = values[Quantity::TailwindMps as usize];
    Ok(Built {
        drag,
        drag_given,
        given: given_list,
        facts: observations.into_iter().chain(inputs).collect(),
        labels,
        mass_given: spec.given.contains_key(&Key::Mass),
        notes,
        changes,
        shot_names: std::iter::once(String::new())
            .chain(spec.shots.iter().map(|s| s.name.clone()))
            .collect(),
        values,
        wind: vec![WindSegment {
            until_m: 1e9,
            tail_mps: tail,
            up_mps: 0.0,
            right_mps: cross,
        }],
        step_m: spec.given.get(&Key::Step).map(|e| e.number().si),
        max_time_s: spec.given.get(&Key::MaxTime).map(|e| e.number().si),
    })
}

impl Built {
    /// The problem for the solver.
    pub fn problem(&self) -> Problem<'_, f64> {
        let v = |q: Quantity| self.values[q as usize];
        let table = match self.drag {
            DragModel::G1 => &G1,
            DragModel::G7 => &G7,
        };
        let weather = Weather {
            station_pressure_pa: v(Quantity::StationPressurePa),
            temperature_k: v(Quantity::TemperatureK),
            humidity: v(Quantity::Humidity),
        };
        // The atmosphere is worked out from the weather; this one is only a
        // placeholder that the problem replaces.
        let placeholder = backsight_core::Atmosphere::icao(0.0).expect("sea level is valid");
        let bc = BallisticCoefficient::from_kg_m2(v(Quantity::BallisticCoefficientKgM2));
        let mut shot = Shot::new(
            Drag::table(table, bc),
            v(Quantity::MuzzleVelocityMps),
            placeholder,
        );
        shot.wind = &self.wind;
        shot.sight_height_m = v(Quantity::SightHeightM);
        shot.look_angle_rad = v(Quantity::LookAngleRad);
        shot.elevation_rad = v(Quantity::ElevationRad);
        shot.azimuth_rad = v(Quantity::AzimuthRad);
        if let Some(s) = self.step_m {
            shot.step_m = s;
        }
        if let Some(t) = self.max_time_s {
            shot.max_time_s = t;
        }
        let mut p = Problem::new(shot);
        p.weather = Some(weather);
        p.facts = &self.facts;
        p.changes = &self.changes;
        // Every problem has a mass, given or not: a value no fact is about
        // is free, which matters only to answers that depend on it, such as
        // energies. The altitude matters only to a sea-level pressure, and
        // nothing else can ask about it.
        p.mass_kg = Some(v(Quantity::MassKg));
        p.altitude_m = self
            .facts
            .iter()
            .any(|f| f.subject == Subject::Derived(Derived::SeaLevelPressurePa))
            .then(|| v(Quantity::AltitudeM));
        p
    }

    /// The facts about the trajectory, one for each label.
    pub fn observations(&self) -> &[Fact<f64>] {
        &self.facts[..self.labels.len()]
    }

    /// The given value a fact stands for, if it is not about the trajectory.
    pub fn given_of(&self, fact: usize) -> Option<&Given> {
        fact.checked_sub(self.labels.len())
            .and_then(|i| self.given.get(i))
    }

    /// What an unknown is called: "moved: elevation" in a later shot.
    pub fn unknown_name(&self, shot: usize, q: Quantity) -> String {
        match self.shot_names.get(shot) {
            Some(name) if !name.is_empty() => format!("{name}: {}", name_of(q)),
            _ => name_of(q).to_string(),
        }
    }

    /// The unknown quantities, in the order the solver lists them.
    pub fn unknowns(&self) -> Vec<Quantity> {
        let (unknowns, n) = self.problem().unknowns();
        unknowns[..n].iter().map(|u| u.quantity).collect()
    }

    /// Whether `q` is unknown with no fact about it or a function of it.
    pub fn is_open(&self, q: Quantity) -> bool {
        !self.facts.iter().any(|f| match f.subject {
            Subject::Input(i) => i == q,
            Subject::Derived(d) => d.needs().contains(&q),
            Subject::Measure(..) => false,
        })
    }

    /// The value a quantity has before solving: given, or where it starts.
    pub fn value(&self, q: Quantity) -> f64 {
        self.values[q as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Changes, gather};

    fn set(items: &[&str]) -> Result<(), String> {
        let changes = Changes {
            set: items.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        check_limits(&gather(&[], &changes)?)
    }

    #[test]
    fn values_out_of_range_name_the_key_and_the_limits() {
        let e = set(&["load.velocity=20000fps"]).unwrap_err();
        assert_eq!(
            e,
            "load.velocity = \"20000fps\" (--set) is out of range: \
             it must be from 3.2808 fps to 9842.5 fps"
        );
        let e = set(&["weather.station_pressure=1000kPa"]).unwrap_err();
        assert!(e.contains("from 20 kPa to 120 kPa"), "{e}");
        let e = set(&["weather.temperature=0K"]).unwrap_err();
        assert!(e.contains("from 200 K to 340 K"), "{e}");
        let e = set(&["weather.temperature=200F"]).unwrap_err();
        assert!(e.contains("from -99.67 F to 152.33 F"), "{e}");
        let e = set(&["settings.max_time=0s"]).unwrap_err();
        assert!(e.contains("above 0 s and at most 300 s"), "{e}");
        let e = set(&["rifle.zero=-100yd"]).unwrap_err();
        assert!(e.ends_with("it must be above 0 yd"), "{e}");
        let e = set(&["settings.step=1km"]).unwrap_err();
        assert!(e.contains("from 0.00001 km to 0.05 km"), "{e}");
        let e = set(&["weather.humidity=150%"]).unwrap_err();
        assert!(e.contains("from 0 % to 100 %"), "{e}");
        let e = set(&["load.bc=0"]).unwrap_err();
        assert!(e.starts_with("load.bc") && e.contains("lb/in2"), "{e}");
    }

    #[test]
    fn values_at_the_limits_are_accepted() {
        set(&[
            "load.velocity=3000m/s",
            "settings.step=1cm",
            "settings.max_time=300s",
            "weather.altitude=11km",
            "weather.temperature=200K",
            "weather.humidity=100%",
            "shot.look_angle=90deg",
            "rifle.sight_height=-1m",
            "wind.from_right=-100m/s",
        ])
        .unwrap();
        for bad in [
            "load.velocity=3000.1m/s",
            "settings.step=0.99cm",
            "settings.max_time=300.1s",
            "weather.altitude=11.1km",
            "shot.look_angle=90.1deg",
            "wind.from_right=-100.1m/s",
            "load.mass=0gr",
        ] {
            assert!(set(&[bad]).is_err(), "{bad} was accepted");
        }
    }
}
