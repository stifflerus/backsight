// SPDX-License-Identifier: GPL-3.0-or-later
//! What the commands print.
use crate::build::{Built, Label, name_of};
use crate::failure::Failure;
use crate::input::{At, Key, Observed, Spec};
use crate::units::{plain, to_unit, to_unit_difference};
use backsight_core::{Analysis, Error, Event, MISSED_SIGMAS, Measure, Quantity, Solution, Stopped};
use clap::ValueEnum;
use std::fmt::Write;

/// The family of units for results, as `--units` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Units {
    Imperial,
    Metric,
}

/// The unit for angles to dial, as `--angle` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Angle {
    Moa,
    Mil,
}

impl Angle {
    /// The unit, as written in values and `--ask`.
    pub fn unit(self) -> &'static str {
        match self {
            Angle::Moa => "moa",
            Angle::Mil => "mil",
        }
    }

    /// The other one, shown beside it where both help.
    pub fn other(self) -> Angle {
        match self {
            Angle::Moa => Angle::Mil,
            Angle::Mil => Angle::Moa,
        }
    }
}

/// Which units to show results in. Angles follow the family unless chosen:
/// shooters working in yards and inches mostly dial moa, and those working
/// in metres and centimetres mostly dial mil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    pub units: Units,
    pub angle: Angle,
}

impl System {
    pub fn new(units: Units, angle: Option<Angle>) -> System {
        let angle = angle.unwrap_or(match units {
            Units::Imperial => Angle::Moa,
            Units::Metric => Angle::Mil,
        });
        System { units, angle }
    }

    pub fn distance(self) -> &'static str {
        match self.units {
            Units::Imperial => "yd",
            Units::Metric => "m",
        }
    }

    /// Unit and decimals for a quantity.
    pub fn unit(self, q: Quantity) -> (&'static str, usize) {
        let imperial = self.units == Units::Imperial;
        match q {
            Quantity::MuzzleVelocityMps if imperial => ("fps", 0),
            Quantity::MuzzleVelocityMps => ("m/s", 1),
            Quantity::BallisticCoefficientKgM2 => ("lb/in2", 3),
            Quantity::ElevationRad | Quantity::AzimuthRad => self.angle_unit(),
            Quantity::SightHeightM if imperial => ("in", 2),
            Quantity::SightHeightM => ("mm", 1),
            Quantity::LookAngleRad => ("deg", 1),
            Quantity::CrosswindMps | Quantity::TailwindMps if imperial => ("mph", 1),
            Quantity::CrosswindMps | Quantity::TailwindMps => ("m/s", 1),
            Quantity::TemperatureK if imperial => ("F", 1),
            Quantity::TemperatureK => ("C", 1),
            Quantity::StationPressurePa if imperial => ("inHg", 2),
            Quantity::StationPressurePa => ("hPa", 1),
            Quantity::Humidity => ("%", 0),
            Quantity::MassKg if imperial => ("gr", 1),
            Quantity::MassKg => ("g", 2),
            Quantity::AltitudeM if imperial => ("ft", 0),
            Quantity::AltitudeM => ("m", 0),
            _ => ("", 3),
        }
    }

    pub fn observed_unit(self, o: Observed) -> (&'static str, usize) {
        let imperial = self.units == Units::Imperial;
        match o {
            Observed::Elevation | Observed::Windage => self.angle_unit(),
            Observed::Height | Observed::Right if imperial => ("in", 1),
            Observed::Height | Observed::Right => ("cm", 1),
            Observed::Velocity if imperial => ("fps", 0),
            Observed::Velocity => ("m/s", 1),
            Observed::Time => ("s", 3),
            Observed::Energy if imperial => ("ft-lb", 0),
            Observed::Energy => ("J", 0),
            Observed::Distance => (self.distance(), 0),
            Observed::Mach => ("", 2),
        }
    }

    /// Unit and decimals for an angle to dial.
    fn angle_unit(self) -> (&'static str, usize) {
        let unit = self.angle.unit();
        (unit, places(unit))
    }

    /// The unit for small heights, such as a vital zone.
    pub fn small_length(self) -> &'static str {
        match self.units {
            Units::Imperial => "in",
            Units::Metric => "cm",
        }
    }
}

pub fn unit_label(unit: &str) -> &str {
    match unit {
        "lb/in2" => "lb/in²",
        // Canonical names are lower case: "f" is how "F" is stored.
        "F" | "f" => "°F",
        "C" | "c" => "°C",
        "k" => "K",
        "deg" => "°",
        u => u,
    }
}

/// A quantity's value, and its uncertainty if given, in display units.
pub fn format_quantity(system: System, q: Quantity, value: f64, sigma: Option<f64>) -> String {
    let (unit, places) = system.unit(q);
    let mut shown = value;
    let mut suffix = "";
    // Winds read better by where they come from.
    if q == Quantity::CrosswindMps {
        shown = -value;
        suffix = if shown >= 0.0 {
            " from the right"
        } else {
            " from the left"
        };
        shown = shown.abs();
    } else if q == Quantity::TailwindMps {
        suffix = if value > 0.0 {
            " tailwind"
        } else {
            " headwind"
        };
        shown = value.abs();
    }
    let mut out = format!(
        "{} {}",
        fixed(to_unit(shown, unit), places),
        unit_label(unit)
    );
    if let Some(s) = sigma {
        let s = to_unit_difference(s, unit);
        if s.is_finite() {
            let _ = write!(out, "  ±{}", fixed(s, places + 1));
        } else {
            out.push_str("  free");
        }
    }
    out.push_str(suffix);
    out
}

/// A solved quantity as (value, "unit ±σ" and any wind side), for aligning.
fn split_quantity(system: System, q: Quantity, value: f64, sigma: f64) -> (String, String) {
    let whole = format_quantity(system, q, value, Some(sigma));
    match whole.split_once(' ') {
        Some((v, rest)) => (v.to_string(), rest.to_string()),
        None => (whole, String::new()),
    }
}

/// A point on the trajectory, in words, in the units it was written in.
pub fn describe_at(at: At) -> String {
    let written = |si: f64, unit: &str| format!("{} {unit}", plain(to_unit(si, unit)));
    match at {
        At::DistanceM(d, u) | At::TimeS(d, u) => written(d, u),
        At::Highest => "the highest point".into(),
        At::Apex => "the apex".into(),
        At::NearZero => "the near zero".into(),
        At::FarZero => "the far zero".into(),
        At::Mach(m) => format!("mach {m}"),
        At::RisingTo(h, u) => format!("rising to {}", written(h, u)),
        At::FallingTo(h, u) => format!("falling to {}", written(h, u)),
        At::Crossing(c) => describe_condition(c, " "),
    }
}

/// A condition in words: "energy 1000 ft-lb", "height = 1 in, falling",
/// with `between` between the measure and its value.
pub fn describe_condition(c: crate::input::Condition, between: &str) -> String {
    let value = if c.unit.is_empty() {
        plain(c.value)
    } else {
        format!("{} {}", plain(to_unit(c.value, c.unit)), unit_label(c.unit))
    };
    let way = match c.direction {
        backsight_core::Direction::Rising => ", rising",
        backsight_core::Direction::Falling => ", falling",
        backsight_core::Direction::Either => "",
    };
    format!("{}{between}{value}{way}", c.observed.name())
}

pub fn describe_label(l: &Label) -> String {
    let at = describe_at(l.at);
    let what = if l.zero {
        format!(
            "zero ({})",
            if l.observed == Observed::Height {
                "height"
            } else {
                "windage"
            }
        )
    } else {
        l.observed.name().to_string()
    };
    format!("{what} at {at} ({})", l.source)
}

/// One line per constraint: what it is.
/// Whether the zero, as used, fixes `q` once the rest is known: its height
/// fixes the elevation and its windage the azimuth.
fn set_by_zero(q: Quantity, spec: &Spec) -> bool {
    spec.given.contains_key(&Key::Zero)
        && match q {
            Quantity::ElevationRad => !spec.drop_zero_height,
            Quantity::AzimuthRad => !spec.drop_zero_windage,
            _ => false,
        }
}

fn hint(q: Quantity, spec: &Spec) -> &'static str {
    match q {
        _ if set_by_zero(q, spec) => "set by the zero, once the rest is known",
        Quantity::MuzzleVelocityMps => "give load.velocity, or observe a velocity",
        Quantity::BallisticCoefficientKgM2 => "give load.bc, or observe at more distances",
        Quantity::ElevationRad => "give rifle.zero, or observe drops",
        Quantity::AzimuthRad => "give rifle.zero, or observe windage",
        Quantity::SightHeightM => "give rifle.sight_height",
        Quantity::LookAngleRad => "give shot.look_angle, or use @level",
        Quantity::CrosswindMps | Quantity::TailwindMps => {
            "give a wind, use @calm, or observe windage"
        }
        Quantity::TemperatureK | Quantity::StationPressurePa | Quantity::Humidity => {
            "give the weather, or a preset such as @icao or @metro"
        }
        Quantity::MassKg => "give load.mass; only energies need it",
        Quantity::AltitudeM => "give weather.altitude; only a sea-level pressure needs it",
        _ => "",
    }
}

/// What would fix an unknown, or how the data finds it.
fn fix(q: Quantity, free: bool, spec: &Spec) -> &'static str {
    if free {
        hint(q, spec)
    } else {
        "found from the data"
    }
}

/// Unknowns, one per line, each with what would fix it: `(quantity, free)`.
fn unknown_table(out: &mut String, heading: &str, unknowns: &[(Quantity, bool)], spec: &Spec) {
    let width = unknowns
        .iter()
        .map(|&(q, _)| name_of(q).chars().count())
        .max()
        .unwrap_or(0);
    if unknowns.iter().any(|&(_, free)| free) {
        let _ = writeln!(out, "{heading:w$}what would fix it", w = width + 4);
    } else {
        let _ = writeln!(out, "{heading}");
    }
    for &(q, free) in unknowns {
        let _ = writeln!(out, "  {:width$}  {}", name_of(q), fix(q, free, spec));
    }
}

/// A tip, when @std would give the three things most often missing at once.
fn std_tip(free: &[Quantity]) -> Option<&'static str> {
    let any = |qs: &[Quantity]| qs.iter().any(|q| free.contains(q));
    (any(&[Quantity::LookAngleRad])
        && any(&[Quantity::CrosswindMps, Quantity::TailwindMps])
        && any(&[
            Quantity::TemperatureK,
            Quantity::StationPressurePa,
            Quantity::Humidity,
        ]))
    .then_some("@std gives a level shot, no wind and the ICAO atmosphere at once")
}

/// How many are free, and what that means.
fn free_line(count: usize, involved: usize) -> String {
    let combination = if count == 1 && involved > 1 {
        " (one combination)"
    } else {
        ""
    };
    format!("Free         {count}{combination}: an answer that depends on it fails")
}

fn notes(out: &mut String, spec: &Spec, built: &Built) {
    for n in spec.notes.iter().chain(&built.notes) {
        let _ = writeln!(out, "{n}");
    }
    if !spec.notes.is_empty() || !built.notes.is_empty() {
        out.push('\n');
    }
}

pub fn check(spec: &Spec, built: &Built, a: &Analysis) -> String {
    let mut out = String::new();
    notes(&mut out, spec, built);
    let mut first = true;
    let mut given = |text: String| {
        let _ = writeln!(
            out,
            "{}{text}",
            if first {
                "Given        "
            } else {
                "             "
            }
        );
        first = false;
    };
    for key in [Key::Drag, Key::Zero, Key::Step, Key::MaxTime] {
        if let Some(e) = spec.given.get(&key) {
            let part = match (key, spec.drop_zero_height, spec.drop_zero_windage) {
                (Key::Zero, true, true) => continue,
                (Key::Zero, true, false) => ", windage only",
                (Key::Zero, false, true) => ", height only",
                _ => "",
            };
            given(format!(
                "{} \"{}\" ({}{part})",
                key.path(),
                e.text,
                e.source
            ));
        }
    }
    for g in &built.given {
        let prior = if g.fact.sigma > 0.0 { ", a prior" } else { "" };
        given(format!("{} \"{}\" ({}{prior})", g.name, g.text, g.source));
    }
    let unknowns = built.unknowns();
    let open: Vec<(Quantity, bool)> = unknowns
        .iter()
        .enumerate()
        .filter(|&(_, &q)| built.is_open(q))
        .map(|(i, &q)| (q, i < a.unknowns && a.is_free(i)))
        .collect();
    if !built.drag_given {
        let _ = writeln!(
            out,
            "Missing      load.drag: say G1 or G7; nothing can be solved without it"
        );
    }
    if open.is_empty() {
        let _ = writeln!(out, "Unknown      nothing");
    } else {
        if !out.is_empty() {
            out.push('\n');
        }
        unknown_table(&mut out, "Unknown", &open, spec);
        out.push('\n');
    }
    let priors = unknowns.len() - open.len();
    let _ = writeln!(
        out,
        "Constraints  {} ({} observed{}, {} prior{})",
        a.constraints,
        built.observations().len(),
        if built.labels.iter().any(|l| l.zero) {
            " including the zero"
        } else {
            ""
        },
        priors,
        if priors == 1 { "" } else { "s" }
    );
    if a.free_count() == 0 && built.drag_given {
        let _ = writeln!(out, "Free         0: ready to solve");
    } else if a.free_count() == 0 {
        let _ = writeln!(out, "Free         0, once load.drag is given");
    } else {
        let free: Vec<_> = (0..a.unknowns)
            .filter(|&i| a.is_free(i))
            .map(|i| unknowns[i])
            .collect();
        let _ = writeln!(out, "{}", free_line(a.free_count(), free.len()));
        if let Some(tip) = std_tip(&free) {
            let _ = writeln!(out, "Tip          {tip}");
        }
    }
    out
}

/// Explains a solver failure.
pub fn error(e: Error) -> String {
    match e {
        Error::InvalidInput(what) => match core_key(what) {
            Some(key) => format!("{key} is out of the range the calculation accepts"),
            None => format!("invalid input: {what}"),
        },
        e => e.to_string(),
    }
}

/// Explains why solving `built` failed: every fact that is not met, with what
/// the bullet did instead, and why the search stopped. The search follows one
/// trajectory from one starting point, so it cannot tell a fact that is
/// impossible from one it did not find, and must not say that it can.
///
/// Each line stands alone, labelled with what it is, so that a program can
/// pick out the ones it wants.
pub fn no_solution(system: System, built: &Built, e: Error) -> Failure {
    let Error::NoSolution(why) = e else {
        return Failure::Unreadable(error(e));
    };
    let unmet = match built.problem().closest() {
        Ok(fit) => missed(system, built, &fit),
        // It never got as far as a fit.
        Err(_) => unreached(system, built),
    };
    let mut out = String::new();
    let mut last = String::new();
    for (fact, did) in unmet {
        let line = format!("unmet: {fact}: {did}\n");
        // The two halves of a zero are one fact, and often one reason.
        if line != last {
            out += &line;
        }
        last = line;
    }
    out += &format!("stopped: {}\n", stopped(system, built, why));
    Failure::Unmet(
        out + "hint: try another starting value or longer settings.max_time, or check the facts",
    )
}

/// Why a search for `built` stopped, naming a limit it hit.
pub fn stopped(system: System, built: &Built, why: Stopped) -> String {
    match why {
        Stopped::AtBound(u) => {
            let (q, name) = (u.quantity, built.unknown_name(u.shot, u.quantity));
            let fit = built.problem().closest();
            match fit.and_then(|fit| fit.value_in(u.shot, q)) {
                Ok(v) => format!(
                    "{name} hit its limit, {}",
                    format_quantity(system, q, v, None)
                ),
                Err(_) => format!("{name} hit its limit"),
            }
        }
        why => why.to_string(),
    }
}

/// How long a flight is followed.
pub fn flight_limit(max_time_s: f64) -> String {
    format!("{} s of flight (settings.max_time)", plain(max_time_s))
}

/// What is said of any place the bullet does not get to.
pub fn not_reached(max_time_s: f64) -> String {
    format!("not reached in {}", flight_limit(max_time_s))
}

/// Every fact whose place the starting trajectory does not get to, each with
/// what the bullet did in the quantity that defines the place.
fn unreached(system: System, built: &Built) -> Vec<(String, String)> {
    let problem = built.problem();
    built
        .observations()
        .iter()
        .zip(&built.labels)
        .filter_map(|(o, l)| match o.subject {
            backsight_core::Subject::Measure(m, at) => Some((m, at, l)),
            _ => None,
        })
        .filter(|&(m, at, _)| problem.model(at, m) == Err(Error::NotReached))
        .filter_map(|(_, at, l)| {
            let did = what_it_did(system, built, at)?;
            Some((format!("{} ({})", l.text, l.source), did))
        })
        .collect()
}

/// What the starting trajectory did in the quantity that defines a place it
/// did not get to.
fn what_it_did(system: System, built: &Built, at: Event<f64>) -> Option<String> {
    let problem = built.problem();
    let mut shot = problem.shot;
    if let Some(w) = problem.weather {
        shot.atmosphere = w.atmosphere().ok()?;
    }
    let time = flight_limit(shot.max_time_s);
    let extent = |m: Measure| shot.fly().and_then(|mut f| f.extent(m)).ok();
    if at.as_time().is_some() {
        return Some(format!("time: followed for {time}"));
    }
    let (measure, target) = match at {
        Event::Highest(_) => {
            return Some(format!("height: no highest point, in {time}"));
        }
        _ if at.as_distance().is_some() => {
            // The farthest point, not the last: a headwind can blow a falling
            // bullet back.
            let d = system.distance();
            let far = to_unit(extent(Measure::DistanceM)?.max, d);
            return Some(format!(
                "distance: farthest {} {d}, in {time}",
                fixed(far, 0)
            ));
        }
        Event::Crossing(m, target, _) => (m, target),
    };
    let observed = Observed::ALL
        .into_iter()
        .find(|&o| crate::build::measure(o) == measure)?;
    let e = match measure {
        // A flight knows no mass, so its energy comes from its speed.
        Measure::EnergyJ => {
            let mass = built.mass_given.then(|| built.value(Quantity::MassKg))?;
            let energy = |v: f64| 0.5 * mass * v * v;
            let e = extent(Measure::SpeedMps)?;
            backsight_core::Extent {
                min: energy(e.min),
                max: energy(e.max),
                first: energy(e.first),
                last: energy(e.last),
                ..e
            }
        }
        m => extent(m)?,
    };
    let (unit, _) = system.observed_unit(observed);
    let v = |x: f64| crate::ask::value_text(x, unit);
    let (first, last, min, max) = (v(e.first), v(e.last), v(e.min), v(e.max));
    // So close that the two read the same.
    let short = if v(target) == max || v(target) == min {
        "just short of "
    } else {
        ""
    };
    let did = if min == max {
        format!("stayed at {min}")
    } else if first == max && last == min {
        format!("from {first} down to {last}")
    } else if first == min && last == max {
        format!("from {first} up to {last}")
    } else if target > e.max {
        format!("highest {short}{max}")
    } else if target < e.min {
        format!("lowest {short}{min}")
    } else {
        format!("from {first} to {last}, staying between {min} and {max}")
    };
    Some(format!("{}: {did}, in {time}", observed.name()))
}

/// Every fact a fit misses by more than [`MISSED_SIGMAS`], each with
/// the value it has there instead, and by how much.
fn missed(system: System, built: &Built, fit: &Solution<f64>) -> Vec<(String, String)> {
    let off = |sigmas: f64| {
        let x = sigmas.abs();
        format!("{}σ off", fixed(x, if x < 100.0 { 1 } else { 0 }))
    };
    fit.residuals()
        .iter()
        .filter(|r| r.normalized().abs() > MISSED_SIGMAS)
        .map(|r| match built.given_of(r.fact) {
            None => {
                let (o, l) = (&built.facts[r.fact], &built.labels[r.fact]);
                let (unit, _) = system.observed_unit(l.observed);
                let did = format!(
                    "{}: {}, not {} ({})",
                    l.observed.name(),
                    crate::ask::value_text(o.value + r.misfit, unit),
                    crate::ask::value_text(o.value, unit),
                    off(r.normalized())
                );
                (format!("{} ({})", l.text, l.source), did)
            }
            Some(g) => {
                let name = g.name;
                let value = g.value() + r.misfit;
                (
                    format!("{name} \"{}\" ({})", g.text, g.source),
                    format!(
                        "{name}: {}, not {} ({})",
                        format_quantity(system, g.quantity, value, None),
                        format_quantity(system, g.quantity, g.value(), None),
                        off(r.normalized())
                    ),
                )
            }
        })
        .collect()
}

/// The key a user gives for a value the core names, where there is one.
fn core_key(name: &str) -> Option<&'static str> {
    Some(match name {
        "muzzle_velocity_mps" => "load.velocity",
        "ballistic coefficient" | "ballistic_coefficient_kg_m2" => "load.bc",
        "sight_height_m" => "rifle.sight_height",
        "look_angle_rad" => "shot.look_angle",
        "elevation_rad" => "rifle.elevation",
        "azimuth_rad" => "rifle.azimuth",
        "step_m" => "settings.step",
        "max_time_s" => "settings.max_time",
        "temperature_k" => "weather.temperature",
        "pressure_pa" | "station_pressure_pa" => {
            "weather.station_pressure (or the station pressure worked out from weather.sea_level_pressure)"
        }
        "humidity" => "weather.humidity",
        "altitude_m" => "weather.altitude",
        "wind" | "crosswind_mps" | "tailwind_mps" => "the wind",
        "mass_kg" => "load.mass",
        _ => return None,
    })
}

/// The failure when answers depend on what the facts leave free: a line for
/// each such answer, then what would fix each free unknown.
pub fn free(spec: &Spec, answers: &[(String, Vec<Quantity>)]) -> Failure {
    let mut out = String::new();
    for (a, free) in answers {
        let names: Vec<&str> = free.iter().map(|&q| name_of(q)).collect();
        let _ = writeln!(out, "free: {a}: depends on {}", names.join(", "));
    }
    let free: Vec<Quantity> = crate::build::QUANTITIES
        .into_iter()
        .filter(|q| answers.iter().any(|(_, free)| free.contains(q)))
        .collect();
    for &q in &free {
        let _ = writeln!(out, "hint: {}: {}", name_of(q), hint(q, spec));
    }
    if let Some(tip) = std_tip(&free) {
        let _ = writeln!(out, "hint: {tip}");
    }
    Failure::Free(out.trim_end().to_string())
}

/// How many facts were weighed, for how many unknowns, and how well they
/// fit.
pub fn status_line(s: &Solution<f64>) -> String {
    let n = s.estimates().len();
    let m = s.residuals().len();
    let free = s.estimates().iter().filter(|e| e.is_free()).count();
    let free = if free > 0 {
        format!(" ({free} free)")
    } else {
        String::new()
    };
    format!(
        "{m} fact{}, {n} unknown{}{free}, χ² {}",
        plural(m),
        plural(n),
        fixed(s.chi_squared(), 2)
    )
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The answers to `--ask` questions, aligned. A question with a set of
/// solutions gets a heading saying how many, and a line for each.
pub fn answers(answered: &[(crate::ask::Ask, crate::ask::Answer)]) -> String {
    use crate::ask::{Answer, count};
    let mut out = String::new();
    if answered.is_empty() {
        return out;
    }
    let _ = writeln!(out, "\n  answers");
    let mut rows = Vec::new();
    let flush = |rows: &mut Vec<Row>, out: &mut String| {
        for line in aligned(rows).lines() {
            let _ = writeln!(out, "  {line}");
        }
        rows.clear();
    };
    for (q, a) in answered {
        match a {
            Answer::Set(s) => {
                flush(&mut rows, &mut out);
                let more = if s.maybe_more { ", or more" } else { "" };
                let _ = writeln!(out, "    {}: {}{more}", q.describe(), count(s.found.len()));
                let found: Vec<Row> = s
                    .found
                    .iter()
                    .map(|f| {
                        let (value, rest) = q.format_value(f.value, f.sigma);
                        (f.label.clone(), value, rest, String::new())
                    })
                    .collect();
                for line in aligned(&found).lines() {
                    let _ = writeln!(out, "    {line}");
                }
                for note in &s.notes {
                    let _ = writeln!(out, "      {note}");
                }
            }
            _ => rows.push(q.row(&q.describe(), a, "")),
        }
    }
    flush(&mut rows, &mut out);
    out
}

/// A row of a report: label, value, unit and uncertainty, and a note.
pub type Row = (String, String, String, String);

/// Rows with each column lined up.
pub fn aligned(rows: &[Row]) -> String {
    aligned_groups(&[rows.to_vec()]).remove(0)
}

/// Groups of rows, each group as its own text, lined up across all groups so
/// that tables printed one after another share their columns.
///
/// Values line up on their last digit. The unit and the uncertainty after it
/// (written as `"unit  ±sigma"`) get columns of their own, as does the note.
pub fn aligned_groups(groups: &[Vec<Row>]) -> Vec<String> {
    struct Cells<'a> {
        label: &'a str,
        value: &'a str,
        unit: &'a str,
        spread: &'a str,
        note: &'a str,
    }
    fn cells(r: &Row) -> Cells<'_> {
        let (label, value, rest, note) = r;
        let (unit, spread) = rest.split_once("  ").unwrap_or((rest.as_str(), ""));
        Cells {
            label,
            value,
            unit,
            spread: spread.trim_start(),
            note,
        }
    }
    let all: Vec<Vec<Cells>> = groups
        .iter()
        .map(|g| g.iter().map(cells).collect())
        .collect();
    let width = |f: for<'b> fn(&'b Cells<'b>) -> &'b str| {
        all.iter()
            .flatten()
            .map(|c| f(c).chars().count())
            .max()
            .unwrap_or(0)
    };
    let wl = width(|c| c.label);
    let wv = width(|c| c.value);
    let wu = width(|c| c.unit);
    let ws = width(|c| c.spread);
    let wn = width(|c| c.note);
    // Notes are mostly numbers with a unit: right-align them so they line up.
    let notes_right = all
        .iter()
        .flatten()
        .filter(|c| !c.note.is_empty())
        .all(|c| {
            c.note
                .split(' ')
                .next()
                .is_some_and(|n| n.parse::<f64>().is_ok())
        });
    all.iter()
        .map(|rows| {
            let mut out = String::new();
            for c in rows {
                let mut line = format!("  {:wl$}  {:>wv$} {:wu$}", c.label, c.value, c.unit);
                if ws > 0 {
                    let _ = write!(line, "  {:ws$}", c.spread);
                }
                if !c.note.is_empty() {
                    if notes_right {
                        let _ = write!(line, "   {:>wn$}", c.note);
                    } else {
                        let _ = write!(line, "   {}", c.note);
                    }
                }
                let _ = writeln!(out, "{}", line.trim_end());
            }
            out
        })
        .collect()
}

pub fn solve(system: System, spec: &Spec, built: &Built, s: &Solution<f64>) -> String {
    let mut out = String::new();
    notes(&mut out, spec, built);
    let _ = writeln!(out, "{}\n", status_line(s));
    let estimates = s.estimates();
    let rows: Vec<Row> = estimates
        .iter()
        .map(|e| {
            let (value, rest) = split_quantity(system, e.quantity, e.value, e.sigma);
            // "unit  ±σ" stays together for aligned(); a wind side after it is a note.
            let (unit, spread) = rest.split_once("  ").unwrap_or((&rest, ""));
            let (spread, side) = spread.split_once(' ').unwrap_or((spread, ""));
            let mut note = side.to_string();
            if e.is_free() {
                note = hint(e.quantity, spec).to_string();
            }
            let rest = if spread.is_empty() {
                unit.to_string()
            } else {
                format!("{unit}  {spread}")
            };
            (built.unknown_name(e.shot, e.quantity), value, rest, note)
        })
        .collect();
    out.push_str(&aligned(&rows));
    let mut pairs = Vec::new();
    for i in 0..estimates.len() {
        for j in i + 1..estimates.len() {
            if estimates[i].is_free() || estimates[j].is_free() {
                continue;
            }
            let r = s.correlation(i, j);
            if r.abs() >= 0.5 {
                let name =
                    |e: &backsight_core::Estimate<f64>| built.unknown_name(e.shot, e.quantity);
                pairs.push(format!(
                    "{}–{} {r:+.2}",
                    name(&estimates[i]),
                    name(&estimates[j])
                ));
            }
        }
    }
    for (i, pair) in pairs.iter().enumerate() {
        if i == 0 {
            let _ = writeln!(out, "\n  correlated   {pair}");
        } else {
            let _ = writeln!(out, "               {pair}");
        }
    }
    let mut defaults: Vec<_> = built
        .labels
        .iter()
        .zip(built.observations())
        .filter(|(l, _)| l.default_sigma)
        .map(|(l, f)| {
            let (unit, places) = system.observed_unit(l.observed);
            format!(
                "±{:.*} {} on {}",
                places + 1,
                to_unit_difference(f.sigma, unit),
                unit,
                describe_label(l)
            )
        })
        .collect();
    defaults.extend(built.given.iter().filter(|g| g.default_sigma).map(|g| {
        let (unit, places) = system.unit(g.quantity);
        format!(
            "±{} {} on {} \"{}\" ({})",
            fixed(to_unit_difference(g.fact.sigma, unit), places + 1),
            unit_label(unit),
            g.name,
            g.text,
            g.source
        )
    }));
    if !defaults.is_empty() {
        let _ = writeln!(out, "\n  default uncertainties used (none given):");
        for d in defaults {
            let _ = writeln!(out, "    {d}");
        }
    }
    out
}

/// A column of a range table.
#[derive(Clone, Debug)]
pub struct Column {
    what: Observed,
    mach: bool,
    unit: String,
}

impl Column {
    pub fn parse(text: &str, system: System) -> Result<Column, String> {
        let mut parts = text.split_whitespace();
        let name = parts.next().unwrap_or("");
        let (what, mach) = match name {
            "elevation" => (Observed::Elevation, false),
            "windage" => (Observed::Windage, false),
            "height" => (Observed::Height, false),
            "right" => (Observed::Right, false),
            "velocity" => (Observed::Velocity, false),
            "time" => (Observed::Time, false),
            "energy" => (Observed::Energy, false),
            "mach" => (Observed::Velocity, true),
            _ => {
                return Err(format!(
                    "unknown column \"{name}\"\n  columns: elevation, windage, height, \
                     right, velocity, mach, energy, time"
                ));
            }
        };
        let unit = match parts.next() {
            None => system.observed_unit(what).0.to_string(),
            Some(u) => {
                crate::units::parse(&format!("1 {u}"), what.dim())
                    .map_err(|e| format!("column \"{text}\": {e}"))?;
                u.to_string()
            }
        };
        Ok(Column { what, mach, unit })
    }

    fn header(&self) -> String {
        if self.mach {
            return "mach".into();
        }
        let name = match self.what {
            Observed::Elevation => "up",
            Observed::Windage => "right",
            Observed::Height => "height",
            Observed::Right => "drift",
            Observed::Velocity => "velocity",
            Observed::Time => "time",
            Observed::Energy => "energy",
            Observed::Distance => "distance",
            Observed::Mach => "mach",
        };
        format!("{name} {}", self.unit)
    }

    fn measure(&self) -> Measure {
        crate::build::measure(self.what)
    }

    /// Whether to show the uncertainty in a text table.
    fn shows_sigma(&self) -> bool {
        !self.mach
            && matches!(
                self.what,
                Observed::Elevation | Observed::Windage | Observed::Height | Observed::Right
            )
    }

    fn places(&self) -> usize {
        places(&self.unit)
    }
}

/// Decimals to show a value in a unit with.
pub fn places(unit: &str) -> usize {
    match unit.to_lowercase().as_str() {
        "lb/in2" => 3,
        "mil" | "mrad" | "inhg" => 2,
        "f" | "c" | "k" | "deg" | "hpa" | "kg/m2" => 1,
        "moa" | "in" | "cm" | "m/s" | "mph" | "km/h" | "ms" => 1,
        "s" | "sec" => 3,
        _ => 0,
    }
}

pub fn default_columns(system: System, has_mass: bool) -> Vec<Column> {
    let mut names = vec!["elevation", "windage", "velocity"];
    if has_mass {
        names.push("energy");
    }
    names.push("time");
    names
        .into_iter()
        .map(|n| Column::parse(n, system).expect("built-in column"))
        .collect()
}

/// How many rows a table over `range` (start, end and step, in metres) has.
/// There is no limit: a table as long as the range and step ask for is
/// printed in full.
pub fn table_rows(range: (f64, f64, f64)) -> usize {
    let (start, end, step) = range;
    ((end - start) / step + 1e-6).floor() as usize + 1
}

/// Decimals for the distance column, so that rows `step` apart (in the unit
/// shown) never look the same: none for whole numbers, as few as show the
/// start and step exactly, or else enough to tell the rows apart.
pub fn distance_places(start: f64, step: f64) -> usize {
    let whole = |x: f64, p: i32| {
        let scaled = x * 10f64.powi(p);
        (scaled - scaled.round()).abs() < 1e-6 * scaled.abs().max(1.0)
    };
    (0..=6)
        .find(|&p| whole(start, p) && whole(step, p))
        .map_or_else(
            || (-step.log10()).ceil().clamp(0.0, 6.0) as usize,
            |p| p as usize,
        )
}

/// A range table, as text or CSV, down to the last row the bullet reaches,
/// and a note on the rows left out if it does not reach them all.
pub fn table(
    system: System,
    spec: &Spec,
    s: &Solution<f64>,
    columns: &[Column],
    range: (f64, f64, f64),
    csv: bool,
) -> Result<(String, Option<String>), Failure> {
    let (start, _, step) = range;
    let shot = s.shot().map_err(error)?;
    // The free unknowns each column depends on, anywhere.
    let mut free = vec![Vec::<Quantity>::new(); columns.len()];
    let mut row_at = |d: f64| -> Result<Vec<(f64, f64)>, Error> {
        let mut row = Vec::new();
        for c in columns {
            let angle = !c.mach && matches!(c.what, Observed::Elevation | Observed::Windage);
            // Angles are undefined at the muzzle.
            if angle && d <= 0.0 {
                row.push((f64::NAN, f64::NAN));
                continue;
            }
            let measure = if c.mach { Measure::Mach } else { c.measure() };
            let p = s.predict(Event::distance(d), measure)?;
            for q in crate::ask::free_of(s, &p) {
                if !free[row.len()].contains(&q) {
                    free[row.len()].push(q);
                }
            }
            if c.mach {
                row.push((p.value, p.sigma));
                continue;
            }
            row.push((
                to_unit(p.value, &c.unit),
                to_unit_difference(p.sigma, &c.unit),
            ));
        }
        Ok(row)
    };
    let mut rows: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut distances = Vec::new();
    // Stop at the first row the bullet does not reach. Distance only grows
    // along the flight, so no row after it is reached either.
    let mut note = None;
    for i in 0..table_rows(range) {
        let d = start + step * i as f64;
        let distance = to_unit(d, system.distance());
        match row_at(d) {
            Ok(row) => rows.push(row),
            Err(Error::NotReached) => {
                note = Some(format!(
                    "{} {} and beyond: {}",
                    plain(distance),
                    system.distance(),
                    not_reached(shot.max_time_s)
                ));
                break;
            }
            Err(e) => return Err(error(e).into()),
        }
        distances.push(distance);
    }
    let free_columns: Vec<(String, Vec<Quantity>)> = columns
        .iter()
        .zip(free)
        .filter(|(_, free)| !free.is_empty())
        .map(|(c, free)| (format!("the {} column", c.header()), free))
        .collect();
    if !free_columns.is_empty() {
        return Err(self::free(spec, &free_columns));
    }

    let places = distance_places(
        to_unit(start, system.distance()),
        to_unit(step, system.distance()),
    );
    let mut out = String::new();
    if csv {
        let mut header = vec![format!("distance_{}", system.distance())];
        for c in columns {
            let h = c.header().replace([' ', '/'], "_");
            header.push(h.clone());
            header.push(format!("{h}_sigma"));
        }
        let _ = writeln!(out, "{}", header.join(","));
        for (d, row) in distances.iter().zip(&rows) {
            let mut cells = vec![fixed(*d, places.max(3))];
            for (c, (v, sg)) in columns.iter().zip(row) {
                // Three places more than the text table: plenty for any use.
                let places = if c.mach { 4 } else { c.places() + 3 };
                let cell = |x: f64| {
                    if x.is_nan() {
                        String::new()
                    } else {
                        fixed(x, places)
                    }
                };
                cells.push(cell(*v));
                cells.push(cell(*sg));
            }
            let _ = writeln!(out, "{}", cells.join(","));
        }
        return Ok((out, note));
    }

    // Each cell is a value and, for some columns, its uncertainty: two
    // sub-columns, so values line up on their last digit and the ± with them.
    let mut header = vec![system.distance().to_string()];
    header.extend(columns.iter().map(|c| c.header()));
    let mut grid: Vec<Vec<(String, String)>> = Vec::new();
    for (d, row) in distances.iter().zip(&rows) {
        let mut cells = vec![(fixed(*d, places), String::new())];
        for (c, (v, sg)) in columns.iter().zip(row) {
            let places = if c.mach { 2 } else { c.places() };
            cells.push(if v.is_nan() {
                ("-".into(), String::new())
            } else if c.shows_sigma() {
                (fixed(*v, places), format!("±{}", fixed(*sg, places)))
            } else {
                (fixed(*v, places), String::new())
            });
        }
        grid.push(cells);
    }
    let width = |j: usize, f: fn(&(String, String)) -> &String| {
        grid.iter()
            .map(|r| f(&r[j]).chars().count())
            .max()
            .unwrap_or(0)
    };
    let layout: Vec<(usize, usize, usize)> = (0..header.len())
        .map(|j| {
            let (wv, ws) = (width(j, |c| &c.0), width(j, |c| &c.1));
            let body = if ws > 0 { wv + 1 + ws } else { wv };
            // A header wider than the values pads the values on the left.
            let pad = header[j].chars().count().saturating_sub(body);
            (pad + wv, ws, pad + body)
        })
        .collect();
    let line: Vec<_> = header
        .iter()
        .zip(&layout)
        .map(|(h, &(_, _, w))| format!("{h:>w$}"))
        .collect();
    let _ = writeln!(out, "{}", line.join("   ").trim_end());
    for r in &grid {
        let line: Vec<_> = r
            .iter()
            .zip(&layout)
            .map(|((v, sg), &(wv, ws, _))| {
                if ws > 0 {
                    format!("{v:>wv$} {sg:ws$}")
                } else {
                    format!("{v:>wv$}")
                }
            })
            .collect();
        let _ = writeln!(out, "{}", line.join("   ").trim_end());
    }
    Ok((out, note))
}

/// A number to fixed places, never shown as "-0.00".
pub fn fixed(v: f64, places: usize) -> String {
    let text = format!("{v:.places$}");
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_string(),
        _ => text,
    }
}

/// The short summary printed above a table.
pub fn table_summary(spec: &Spec, built: &Built, s: &Solution<f64>) -> String {
    let mut out = String::new();
    notes(&mut out, spec, built);
    let _ = writeln!(out, "{}\n", status_line(s));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_have_every_row_asked_for() {
        let yd = 0.9144;
        let rows = |a: f64, b: f64, s: f64| table_rows((a * yd, b * yd, s * yd));
        assert_eq!(rows(100.0, 1000.0, 100.0), 10);
        assert_eq!(rows(0.0, 0.0, 1.0), 1);
        assert_eq!(rows(0.0, 100.0, 0.01), 10_001);
        // Past the old limit of 10,001 rows: 0..100 yd every millimetre.
        assert_eq!(table_rows((0.0, 100.0 * yd, 0.001)), 91_441);
        assert_eq!(table_rows((0.0, 1000.0, 0.01)), 100_001);
    }

    #[test]
    fn the_distance_column_tells_rows_apart() {
        assert_eq!(distance_places(100.0, 100.0), 0);
        assert_eq!(distance_places(0.0, 1.5), 1);
        assert_eq!(distance_places(0.0, 0.25), 2);
        assert_eq!(distance_places(0.5, 1.0), 1);
        // 1 mm in yards is 0.0010936 yd, never whole: enough places that
        // rows a step apart differ.
        let step = 0.001 / 0.9144;
        let p = distance_places(0.0, step);
        assert_eq!(p, 3);
        let shown: Vec<String> = (0..20).map(|i| fixed(i as f64 * step, p)).collect();
        assert!(shown.windows(2).all(|w| w[0] != w[1]), "{shown:?}");
        // A step that is whole after float noise is still whole.
        assert_eq!(distance_places(0.0, 0.1 * 3.0), 1);
    }

    #[test]
    fn uncertainties_round_at_a_fixed_precision() {
        let shown = |sigma: f64| {
            format_quantity(
                System::new(Units::Imperial, None),
                Quantity::MuzzleVelocityMps,
                800.0,
                Some(sigma),
            )
        };
        assert!(shown(0.3048).ends_with("±1.0"), "{}", shown(0.3048));
        // Known so well that it rounds to nothing: no extra digits.
        assert!(shown(3e-5).ends_with("±0.0"), "{}", shown(3e-5));
    }
}
