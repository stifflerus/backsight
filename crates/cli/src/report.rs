// SPDX-License-Identifier: GPL-3.0-or-later
//! What the commands print.
use crate::build::{Built, Label, name_of};
use crate::input::{At, Key, Observed, Spec};
use crate::units::{plain, to_unit, to_unit_difference};
use backsight_core::{Analysis, Error, Event, Measure, Quantity, Solution, Status};
use clap::ValueEnum;
use std::fmt::Write;

/// Which units to show results in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum System {
    Imperial,
    Metric,
}

impl System {
    pub fn distance(self) -> &'static str {
        match self {
            System::Imperial => "yd",
            System::Metric => "m",
        }
    }

    /// Unit and decimals for a quantity.
    fn unit(self, q: Quantity) -> (&'static str, usize) {
        let imperial = self == System::Imperial;
        match q {
            Quantity::MuzzleVelocityMps if imperial => ("fps", 0),
            Quantity::MuzzleVelocityMps => ("m/s", 1),
            Quantity::BallisticCoefficientKgM2 => ("lb/in2", 3),
            Quantity::ElevationRad | Quantity::AzimuthRad => ("mil", 2),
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
            _ => ("", 3),
        }
    }

    pub fn observed_unit(self, o: Observed) -> (&'static str, usize) {
        let imperial = self == System::Imperial;
        match o {
            Observed::Elevation | Observed::Windage => ("mil", 2),
            Observed::Height | Observed::Right if imperial => ("in", 1),
            Observed::Height | Observed::Right => ("cm", 1),
            Observed::Velocity if imperial => ("fps", 0),
            Observed::Velocity => ("m/s", 1),
            Observed::Time => ("s", 3),
            Observed::Energy if imperial => ("ft-lb", 0),
            Observed::Energy => ("J", 0),
            Observed::Distance => (self.distance(), 0),
        }
    }

    /// The unit for small heights, such as a vital zone.
    pub fn small_length(self) -> &'static str {
        match self {
            System::Imperial => "in",
            System::Metric => "cm",
        }
    }
}

pub fn unit_label(unit: &str) -> &str {
    match unit {
        "lb/in2" => "lb/in²",
        "F" => "°F",
        "C" => "°C",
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
            let _ = write!(out, "  ±{s:.*}", places + 1);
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
    }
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
fn constraint_name(built: &Built, index: usize) -> String {
    match index.checked_sub(built.labels.len()) {
        None => describe_label(&built.labels[index]),
        Some(_) => "a prior".into(),
    }
}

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
            "give the weather, or use a preset such as @icao or @metro"
        }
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
fn std_tip(out: &mut String, free: &[Quantity]) {
    let any = |qs: &[Quantity]| qs.iter().any(|q| free.contains(q));
    if any(&[Quantity::LookAngleRad])
        && any(&[Quantity::CrosswindMps, Quantity::TailwindMps])
        && any(&[
            Quantity::TemperatureK,
            Quantity::StationPressurePa,
            Quantity::Humidity,
        ])
    {
        let _ = writeln!(
            out,
            "Tip          @std gives a level shot, no wind and the ICAO atmosphere at once"
        );
    }
}

/// How many are free, and what that means.
fn free_line(count: usize, involved: usize) -> String {
    let combination = if count == 1 && involved > 1 {
        " (one combination)"
    } else {
        ""
    };
    format!("Free         {count}{combination}: every command but check needs 0")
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
    for key in [Key::Drag, Key::Zero, Key::Mass, Key::Step, Key::MaxTime] {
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
        let prior = if g.sigma.is_some() { ", a prior" } else { "" };
        given(format!(
            "{} \"{}\" ({}{prior})",
            name_of(g.quantity),
            g.text,
            g.source
        ));
    }
    let open: Vec<(Quantity, bool)> = built
        .unknowns
        .iter()
        .enumerate()
        .filter(|&(i, _)| built.is_open(i))
        .map(|(i, u)| (u.quantity, i < a.unknowns && a.is_free(i)))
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
    let priors = built.unknowns.len() - open.len();
    let _ = writeln!(
        out,
        "Constraints  {} ({} observed{}, {} prior{})",
        a.constraints,
        built.observations.len(),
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
            .map(|i| built.unknowns[i].quantity)
            .collect();
        let _ = writeln!(out, "{}", free_line(a.free_count(), free.len()));
        std_tip(&mut out, &free);
    }
    out
}

/// Explains a solver failure.
pub fn error(e: Error) -> String {
    match e {
        Error::InvalidInput(what) => format!("invalid input: {what}"),
        Error::NotReached => {
            "the trajectory does not reach an observation or table row within settings.max_time"
                .into()
        }
        Error::Unreachable => {
            "no values of the unknowns reach the observations\n  a target may be out of range, \
             or the data may be wrong"
                .into()
        }
        Error::NoConvergence => "the solver did not settle on an answer".into(),
        Error::AtBound(q) => format!(
            "the best fit puts {} at the edge of its valid range; check the data",
            name_of(q)
        ),
        e => e.to_string(),
    }
}

/// Fails unless the solution determines every unknown.
pub fn require_determined(spec: &Spec, solution: &Solution<f64>) -> Result<(), String> {
    if solution.status() != Status::Underdetermined {
        return Ok(());
    }
    let free: Vec<_> = solution
        .estimates()
        .iter()
        .filter(|e| e.free)
        .map(|e| e.quantity)
        .collect();
    let count = solution.estimates().len() - solution.rank();
    let mut out = format!("{count} free, but this command needs 0\n");
    let rows: Vec<_> = free.iter().map(|&q| (q, true)).collect();
    unknown_table(&mut out, "Free", &rows, spec);
    std_tip(&mut out, &free);
    Err(out.trim_end().to_string())
}

fn status_line(built: &Built, s: &Solution<f64>) -> String {
    let n = s.estimates().len();
    let m = s.residuals().len();
    let worst = s.worst().map(|w| {
        let index = s
            .residuals()
            .iter()
            .position(|r| std::ptr::eq(r, w))
            .unwrap_or(0);
        (w.normalized().abs(), constraint_name(built, index))
    });
    let counts = format!("{m} constraint{}, {n} unknown{}", plural(m), plural(n));
    match (s.status(), worst) {
        (Status::Inconsistent, Some((x, what))) => {
            format!("Inconsistent: {counts}\n  {what} misses by {x:.1}σ. Check or remove it.")
        }
        (Status::Determined, _) => format!("Determined: {counts}, fitted exactly"),
        (Status::Overdetermined, Some((x, _))) => {
            format!("Overdetermined: {counts}, all fit within {x:.1}σ")
        }
        (Status::WeaklyDetermined, _) => format!(
            "Weakly determined: {counts}\n  unknowns marked \"weak\" are too uncertain to rely on"
        ),
        (status, _) => format!("{status:?}: {counts}"),
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The answers to `--ask` questions, aligned.
pub fn answers(answered: &[(crate::ask::Ask, crate::ask::Answer)]) -> String {
    let mut out = String::new();
    if answered.is_empty() {
        return out;
    }
    let rows: Vec<_> = answered
        .iter()
        .map(|(q, a)| {
            let (value, rest) = q.format(*a);
            (q.describe(), value, rest, String::new())
        })
        .collect();
    let _ = writeln!(out, "\n  answers");
    for line in aligned(&rows).lines() {
        let _ = writeln!(out, "  {line}");
    }
    out
}

/// A row of a report: label, value, unit and uncertainty, and a note.
pub type Row = (String, String, String, String);

/// Rows with each column lined up.
pub fn aligned(rows: &[Row]) -> String {
    let width =
        |f: fn(&Row) -> &String| rows.iter().map(|r| f(r).chars().count()).max().unwrap_or(0);
    let (w0, w1, w2) = (width(|r| &r.0), width(|r| &r.1), width(|r| &r.2));
    let mut out = String::new();
    for (label, value, rest, note) in rows {
        let line = format!("  {label:w0$}  {value:>w1$} {rest:w2$}   {note}");
        let _ = writeln!(out, "{}", line.trim_end());
    }
    out
}

pub fn solve(system: System, spec: &Spec, built: &Built, s: &Solution<f64>) -> String {
    let mut out = String::new();
    notes(&mut out, spec, built);
    let _ = writeln!(out, "{}\n", status_line(built, s));
    let estimates = s.estimates();
    let width = estimates
        .iter()
        .map(|e| name_of(e.quantity).len())
        .max()
        .unwrap_or(0);
    let parts: Vec<_> = estimates
        .iter()
        .map(|e| split_quantity(system, e.quantity, e.value, e.sigma))
        .collect();
    let value_width = parts.iter().map(|p| p.0.chars().count()).max().unwrap_or(0);
    for (e, (value, rest)) in estimates.iter().zip(&parts) {
        let _ = writeln!(
            out,
            "  {:width$}  {value:>value_width$} {rest}{}",
            name_of(e.quantity),
            if e.weak { "  (weak)" } else { "" }
        );
    }
    let mut pairs = Vec::new();
    for i in 0..estimates.len() {
        for j in i + 1..estimates.len() {
            let r = s.correlation(i, j);
            if r.abs() >= 0.5 {
                pairs.push(format!(
                    "{}–{} {r:+.2}",
                    name_of(estimates[i].quantity),
                    name_of(estimates[j].quantity)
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
    let defaults: Vec<_> = s
        .residuals()
        .iter()
        .enumerate()
        .filter(|(_, r)| r.default_sigma)
        .map(|(i, r)| {
            let (unit, places) = match built.labels.get(i) {
                Some(l) => system.observed_unit(l.observed),
                None => ("", 3),
            };
            format!(
                "±{:.*} {} on {}",
                places + 1,
                to_unit_difference(r.sigma, unit),
                unit,
                constraint_name(built, i)
            )
        })
        .collect();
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

    pub fn needs_mass(&self) -> bool {
        !self.mach && self.what == Observed::Energy
    }

    fn places(&self) -> usize {
        places(&self.unit)
    }
}

/// Decimals to show a value in a unit with.
pub fn places(unit: &str) -> usize {
    match unit.to_lowercase().as_str() {
        "mil" | "mrad" => 2,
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

/// The range table, as text or CSV.
pub fn table(
    system: System,
    s: &Solution<f64>,
    columns: &[Column],
    range: (f64, f64, f64),
    csv: bool,
) -> Result<String, String> {
    let (start, end, step) = range;
    let shot = s.shot().map_err(error)?;
    let mut rows: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut distances = Vec::new();
    let mut i = 0;
    loop {
        let d = start + step * i as f64;
        if d > end + step * 1e-6 || i > 10_000 {
            break;
        }
        i += 1;
        let mut row = Vec::new();
        for c in columns {
            let angle = !c.mach && matches!(c.what, Observed::Elevation | Observed::Windage);
            // Angles are undefined at the muzzle.
            if angle && d <= 0.0 {
                row.push((f64::NAN, f64::NAN));
                continue;
            }
            if c.mach {
                let m = shot.at_distance(d).map_err(error)?.mach;
                row.push((m, f64::NAN));
                continue;
            }
            let p = s.predict(Event::Distance(d), c.measure()).map_err(error)?;
            row.push((
                to_unit(p.value, &c.unit),
                to_unit_difference(p.sigma, &c.unit),
            ));
        }
        distances.push(to_unit(d, system.distance()));
        rows.push(row);
    }

    let mut out = String::new();
    if csv {
        let mut header = vec![format!("distance_{}", system.distance())];
        for c in columns {
            let h = c.header().replace([' ', '/'], "_");
            header.push(h.clone());
            if !c.mach {
                header.push(format!("{h}_sigma"));
            }
        }
        let _ = writeln!(out, "{}", header.join(","));
        for (d, row) in distances.iter().zip(&rows) {
            let mut cells = vec![fixed(*d, 3)];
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
                if !c.mach {
                    cells.push(cell(*sg));
                }
            }
            let _ = writeln!(out, "{}", cells.join(","));
        }
        return Ok(out);
    }

    let mut grid = vec![{
        let mut h = vec![system.distance().to_string()];
        h.extend(columns.iter().map(|c| c.header()));
        h
    }];
    for (d, row) in distances.iter().zip(&rows) {
        let mut cells = vec![format!("{d:.0}")];
        for (c, (v, sg)) in columns.iter().zip(row) {
            let places = if c.mach { 2 } else { c.places() };
            cells.push(if v.is_nan() {
                "-".into()
            } else if c.shows_sigma() {
                format!("{} ±{sg:.places$}", fixed(*v, places))
            } else {
                fixed(*v, places)
            });
        }
        grid.push(cells);
    }
    let widths: Vec<usize> = (0..grid[0].len())
        .map(|j| grid.iter().map(|r| r[j].chars().count()).max().unwrap_or(0))
        .collect();
    for r in &grid {
        let line: Vec<_> = r
            .iter()
            .zip(&widths)
            .map(|(cell, w)| format!("{cell:>w$}"))
            .collect();
        let _ = writeln!(out, "{}", line.join("   ").trim_end());
    }
    Ok(out)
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
    let _ = writeln!(out, "{}\n", status_line(built, s));
    out
}
