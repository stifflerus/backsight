// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands that are recipes on `solve`.
//!
//! Each one adds constraints, removes some and asks questions: nothing that
//! `solve` cannot do. A [`Plan`] holds the recipe, so that `--explain` can
//! print the `solve` command it stands for.
use crate::ask::{Answer, Ask, Asked, value_in};
use crate::build::{self, Built};
use crate::input::{self, Changes, Key, Spec};
use crate::report::{self, Row, System, Units, aligned, aligned_groups, fixed};
use crate::units::{self, Dim};
use crate::{Inputs, Recipe};
use backsight_core::{Quantity, Solution, Status};
use std::sync::atomic::{AtomicBool, Ordering};

/// The exit status under `--strict` when a result fails its own check. 1 is
/// an error and 2 a mistake in the command line, so this is 3.
pub const FAILED_CHECK_STATUS: u8 = 3;

static FAILED_CHECK: AtomicBool = AtomicBool::new(false);

/// Notes, under `--strict`, that the result failed its own check, so that
/// the program exits with [`FAILED_CHECK_STATUS`] once it has printed.
pub fn fail_check() {
    FAILED_CHECK.store(true, Ordering::Relaxed);
}

pub fn check_failed() -> bool {
    FAILED_CHECK.load(Ordering::Relaxed)
}

/// Whether a solved status fails the solve's own check: the data
/// contradicts itself, or leaves an answer too vague to rely on.
pub fn fails_check(status: Status) -> bool {
    matches!(status, Status::Inconsistent | Status::WeaklyDetermined)
}

/// What a command adds to the user's inputs.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The command's name, shown as the source of what it adds.
    pub name: &'static str,
    pub set: Vec<String>,
    pub free: Vec<String>,
    pub drop: Vec<String>,
    pub observe: Vec<String>,
    pub asks: Vec<String>,
}

/// A solved problem and the answers to its questions.
pub struct Run<'a> {
    pub spec: &'a Spec,
    pub built: &'a Built,
    pub solution: &'a Solution<'a, f64>,
    pub answers: Vec<(Ask, Answer)>,
}

fn key_of(set: &str) -> &str {
    set.split_once('=').map_or(set, |(k, _)| k).trim()
}

/// The user's changes with the plan's added. Where both set the same key,
/// the plan's value is used.
pub fn changes(inputs: &Inputs, plan: &Plan) -> Changes {
    let planned: Vec<&str> = plan.set.iter().map(|s| key_of(s)).collect();
    let mut set: Vec<String> = inputs
        .set
        .iter()
        .filter(|s| !planned.contains(&key_of(s)))
        .cloned()
        .collect();
    set.extend(plan.set.iter().cloned());
    let union = |mine: &[String], theirs: &[String]| {
        let mut all = mine.to_vec();
        all.extend(theirs.iter().filter(|t| !mine.contains(t)).cloned());
        all
    };
    let mut observe: Vec<(String, String)> = inputs
        .observe
        .iter()
        .map(|o| (o.clone(), "--observe".to_string()))
        .collect();
    observe.extend(
        plan.observe
            .iter()
            .map(|o| (o.clone(), plan.name.to_string())),
    );
    Changes {
        set,
        free: union(&inputs.free, &plan.free),
        freed_by_command: plan
            .free
            .iter()
            .filter(|f| !inputs.free.contains(f))
            .cloned()
            .collect(),
        drop: union(&inputs.drop, &plan.drop),
        observe,
    }
}

/// The user's inputs read and built, without the plan or solving: to see
/// what is given before choosing a recipe.
fn facts(inputs: &Inputs) -> Result<(Spec, Built), String> {
    let spec = input::gather(&inputs.files, &changes(inputs, &Plan::default()))?;
    let built = build::build(&spec)?;
    Ok((spec, built))
}

/// Reads, builds and solves, insists that nothing is free, answers the
/// plan's questions, and hands everything to `f`.
pub fn solved<T>(
    inputs: &Inputs,
    plan: &Plan,
    f: impl FnOnce(Run) -> Result<T, String>,
) -> Result<T, String> {
    let spec = input::gather(&inputs.files, &changes(inputs, plan))?;
    let built = build::build(&spec)?;
    let asks = plan
        .asks
        .iter()
        .map(|a| Ask::parse(a, inputs.system()))
        .collect::<Result<Vec<_>, _>>()?;
    if built.mass_kg.is_none() && asks.iter().any(Ask::needs_mass) {
        return Err("a question involving energy needs load.mass".into());
    }
    let problem = built.problem();
    let solution = problem.solve().map_err(|e| match e {
        backsight_core::Error::NotReached => {
            report::unreached(inputs.system(), &built).unwrap_or_else(|| report::error(e))
        }
        _ => report::error(e),
    })?;
    report::require_determined(&spec, &solution)?;
    if inputs.strict && fails_check(solution.status()) {
        fail_check();
    }
    let mut answers = Vec::new();
    for a in asks {
        let answer = match a.asked {
            Asked::Key(_) => crate::invert::answer(inputs, plan, &a, &solution)?,
            Asked::Measure(_) => a.answer(&solution)?,
        };
        answers.push((a, answer));
    }
    f(Run {
        spec: &spec,
        built: &built,
        solution: &solution,
        answers,
    })
}

/// Quotes a word for a POSIX shell, if it needs it.
fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@%+-./:=_,".contains(c));
    if plain {
        return word.to_string();
    }
    let mut out = String::from('"');
    for c in word.chars() {
        if matches!(c, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The `solve` command a plan stands for.
pub fn explain(inputs: &Inputs, plan: &Plan) -> String {
    let c = changes(inputs, plan);
    let mut words = vec!["backsight".to_string(), "solve".to_string()];
    words.extend(inputs.files.iter().map(|f| quote(f)));
    let mut option = |name: &str, values: &[String]| {
        for v in values {
            words.push(name.to_string());
            words.push(quote(v));
        }
    };
    // A value the command frees is only where the solver starts, and `solve`
    // refuses a key that is both set and free, so leave it out.
    let set: Vec<String> = c
        .set
        .iter()
        .filter(|s| !c.freed_by_command.iter().any(|f| f == key_of(s)))
        .cloned()
        .collect();
    option("--set", &set);
    option("--free", &c.free);
    option("--drop", &c.drop);
    let observed: Vec<String> = c.observe.into_iter().map(|(o, _)| o).collect();
    option("--observe", &observed);
    option("--ask", &plan.asks);
    if inputs.units == Units::Metric {
        words.push("--units".into());
        words.push("metric".into());
    }
    if let Some(angle) = inputs.angle {
        words.push("--angle".into());
        words.push(angle.unit().into());
    }
    if inputs.strict {
        words.push("--strict".into());
    }
    words.join(" ") + "\n"
}

/// The questions about where the trajectory meets the line of sight, in the
/// order [`crossings`] expects.
fn crossing_asks(system: System) -> Vec<String> {
    let (d, h) = (system.distance(), system.small_length());
    vec![
        format!("height {h} at highest"),
        format!("distance {d} at highest"),
        format!("distance {d} at near zero"),
        format!("distance {d} at far zero"),
    ]
}

/// Rows for the near zero, the far zero and the highest point, and a note
/// to print after them. When the highest point is within its own
/// uncertainty of the line of sight, the near zero may not exist at all, and
/// it is shown without a ±.
fn crossings(system: System, answered: &[(Ask, Answer)]) -> (Vec<Row>, String) {
    let h = system.small_length();
    let top = value_in(&answered[0].1, h);
    let row = |label: &str, (ask, answer): &(Ask, Answer), note: String| {
        let (value, rest) = ask.format(answer);
        (label.to_string(), value, rest, note)
    };
    match top {
        Some((height, spread)) if height > 0.0 => {
            let doubtful = height < 2.0 * spread;
            let mut near = row("near zero", &answered[2], String::new());
            if doubtful && answered[2].1 != Answer::Never {
                near.2 = report::unit_label(&answered[2].0.unit).to_string();
                near.3 = "may not exist; see below".into();
            }
            let places = if height < 1.0 { 2 } else { 1 };
            let rows = vec![
                near,
                row("far zero", &answered[3], String::new()),
                row(
                    "highest point",
                    &answered[1],
                    format!("{} {h} above the line of sight", fixed(height, places)),
                ),
            ];
            let note = if doubtful {
                format!(
                    "  The highest point is only {} {h} (±{}) above the line of sight.\n  \
                     So the bullet may only touch the line, or not reach it at all.\n  \
                     Where it crosses is not well defined. A farther zero gives clear crossings.\n",
                    fixed(height, 2),
                    fixed(spread, 2)
                )
            } else {
                String::new()
            };
            (rows, note)
        }
        _ => (
            vec![
                (
                    "near zero".into(),
                    "none".into(),
                    String::new(),
                    String::new(),
                ),
                (
                    "far zero".into(),
                    "none".into(),
                    String::new(),
                    String::new(),
                ),
            ],
            "  The bullet never rises above the line of sight.\n".into(),
        ),
    }
}

/// The crossings as text, with any note after a blank line.
fn crossing_text(system: System, answered: &[(Ask, Answer)]) -> String {
    let (rows, note) = crossings(system, answered);
    let mut out = aligned(&rows);
    if !note.is_empty() {
        out += "\n";
        out += &note;
    }
    out
}

/// The angle unit to dial in, and the other one to show beside it.
fn angle_units(system: System) -> (&'static str, &'static str) {
    (system.angle.unit(), system.angle.other().unit())
}

/// Checks a distance given to an option, so that a mistake is reported
/// against the option the user typed, not a question built from it.
fn distance_option(option: &str, d: &str) -> Result<(), String> {
    let v = units::parse(d, Dim::Length).map_err(|e| format!("{option}: {e}"))?;
    if v.sigma.is_some() {
        return Err(format!(
            "{option} \"{d}\": the distance cannot have an uncertainty"
        ));
    }
    if v.si <= 0.0 {
        return Err(format!(
            "{option} \"{d}\": an angle to dial is not defined at the muzzle or behind it; \
             give a distance beyond it"
        ));
    }
    Ok(())
}

pub fn dope(recipe: &Recipe, distances: &[String]) -> Result<String, String> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let (angle, other) = angle_units(system);
    let (_, built) = facts(inputs)?;
    let mut plan = Plan {
        name: "dope",
        ..Default::default()
    };
    for d in distances {
        distance_option("--at", d)?;
        let v = system.observed_unit(input::Observed::Velocity).0;
        let mut asks = vec![
            format!("elevation {angle} at {d}"),
            format!("elevation {other} at {d}"),
            format!("windage {angle} at {d}"),
            format!("windage {other} at {d}"),
            format!("height {} at {d}", system.small_length()),
            format!("velocity {v} at {d}"),
            format!("time s at {d}"),
        ];
        if built.mass_kg.is_some() {
            asks.push(format!(
                "energy {} at {d}",
                system.observed_unit(input::Observed::Energy).0
            ));
        }
        plan.asks.extend(asks);
    }
    if recipe.explain {
        return Ok(explain(inputs, &plan));
    }
    solved(inputs, &plan, |run| {
        let mut out = report::table_summary(run.spec, run.built, run.solution);
        let per = if built.mass_kg.is_some() { 8 } else { 7 };
        let mut groups = Vec::new();
        for block in run.answers.chunks(per) {
            let mut rows = Vec::new();
            let angle = |i: usize, up: &str, down: &str| {
                let (ask, answer) = &block[i];
                let (value, rest) = ask.format(answer);
                let shown = value_in(answer, angle).map_or(0.0, |v| v.0);
                let way = if shown < 0.0 { down } else { up };
                let value = value.trim_start_matches('-').to_string();
                // No figure in the other unit where there is no answer.
                let beside = value_in(&block[i + 1].1, other).map_or_else(String::new, |v| {
                    format!("{} {other}", fixed(v.0.abs(), report::places(other)))
                });
                (way.to_string(), value, rest, beside)
            };
            rows.push(angle(0, "up", "down"));
            rows.push(angle(2, "right", "left"));
            for (label, i) in [("height", 4), ("velocity", 5), ("energy", 7), ("time", 6)] {
                if let Some((ask, answer)) = block.get(i) {
                    let (value, rest) = ask.format(answer);
                    rows.push((label.to_string(), value, rest, String::new()));
                }
            }
            groups.push(rows);
        }
        for (i, (d, table)) in distances.iter().zip(aligned_groups(&groups)).enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&format!("{}\n", units::shown(d)));
            out.push_str(&table);
        }
        Ok(out)
    })
}

pub fn zero(recipe: &Recipe, to: Option<&str>) -> Result<String, String> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let (angle, other) = angle_units(system);
    let (spec, _) = facts(inputs)?;
    let mut first = Plan {
        name: "zero",
        asks: crossing_asks(system),
        ..Default::default()
    };
    let second = match to {
        None => None,
        Some(d) => {
            distance_option("--move", d)?;
            first.asks.push(format!("elevation {angle} at {d}"));
            first.asks.push(format!("elevation {other} at {d}"));
            let mut plan = Plan {
                name: "zero",
                set: vec![format!("rifle.zero={}", d.trim())],
                asks: crossing_asks(system),
                ..Default::default()
            };
            if spec.given.contains_key(&Key::Elevation) {
                plan.free.push("rifle.elevation".into());
            }
            Some((units::shown(d), plan))
        }
    };
    if recipe.explain {
        let mut out = explain(inputs, &first);
        if let Some((_, plan)) = &second {
            out += &explain(inputs, plan);
        }
        return Ok(out);
    }
    let mut out = solved(inputs, &first, |run| {
        let mut out = report::table_summary(run.spec, run.built, run.solution);
        match run.spec.given.get(&Key::Zero) {
            Some(z) if !run.spec.drop_zero_height => {
                out += &format!("Zeroed at {} ({})\n", z.text, z.source);
            }
            _ => out += "As given\n",
        }
        out += &crossing_text(system, &run.answers[..4]);
        if let Some((d, _)) = &second {
            let (ask, answer) = &run.answers[4];
            let (value, rest) = ask.format(answer);
            let way = if value.starts_with('-') { "down" } else { "up" };
            let beside = value_in(&run.answers[5].1, other).map_or_else(String::new, |v| {
                format!("   ({} {other})", fixed(v.0.abs(), report::places(other)))
            });
            out += &format!(
                "\nMoved to {d}: dial {way} {} {rest}{beside}\n",
                value.trim_start_matches('-'),
            );
        }
        Ok(out)
    })?;
    if let Some((_, plan)) = &second {
        out += &solved(inputs, plan, |run| Ok(crossing_text(system, &run.answers)))?;
    }
    Ok(out)
}

pub fn mpbr(recipe: &Recipe, vital: &str) -> Result<String, String> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let size = units::parse(vital, Dim::Length).map_err(|e| format!("--vital: {e}"))?;
    if size.sigma.is_some() || size.si <= 0.0 {
        return Err(format!(
            "--vital \"{vital}\": give the height of the vital zone, above zero"
        ));
    }
    let (number, unit) = units::number_and_unit(vital)?;
    let half = number / 2.0;
    let (spec, built) = facts(inputs)?;
    let d = system.distance();
    let mut plan = Plan {
        name: "mpbr",
        observe: vec![format!(
            "height {half}{unit}+-{}{unit} at highest",
            half / 1000.0
        )],
        asks: vec![
            format!("distance {d} at far zero"),
            format!("distance {d} at near zero"),
            format!("distance {d} at highest"),
            format!("distance {d} at falling to -{half}{unit}"),
        ],
        ..Default::default()
    };
    let sight = built.value(Quantity::SightHeightM);
    let low_start = sight > size.si / 2.0;
    if low_start {
        plan.asks
            .push(format!("distance {d} at rising to -{half}{unit}"));
    }
    // Most ranges are 100 yd or 100 m: where to put the bullet there for
    // the zero that gives the MPBR.
    plan.asks
        .push(format!("height {} at 100{d}", system.small_length()));
    if spec.given.contains_key(&Key::Zero) {
        plan.drop.push("rifle.zero.height".into());
    }
    if spec.given.contains_key(&Key::Elevation) {
        plan.free.push("rifle.elevation".into());
    }
    if recipe.explain {
        return Ok(explain(inputs, &plan));
    }
    solved(inputs, &plan, |run| {
        let mut out = format!(
            "mpbr        stays within {half} {unit} of the line of sight out to the MPBR\n"
        );
        out += &report::table_summary(run.spec, run.built, run.solution);
        let a = &run.answers;
        let row = |label: &str, i: usize, note: &str| {
            let (value, rest) = a[i].0.format(&a[i].1);
            (label.to_string(), value, rest, note.to_string())
        };
        let mut rows = vec![
            row("zero at", 0, "set your zero here"),
            row("near zero", 1, ""),
            row(
                "highest point",
                2,
                &format!("{half} {unit} above the line of sight"),
            ),
        ];
        if low_start {
            rows.push(row(
                "near limit",
                4,
                &format!("rises through -{half} {unit}"),
            ));
        } else {
            let h = system.small_length();
            rows.push((
                "near limit".into(),
                "muzzle".into(),
                String::new(),
                format!(
                    "the sight height, {} {h}, is within {half} {unit}",
                    fixed(units::to_unit(sight, h), 1)
                ),
            ));
        }
        rows.push(row(
            &format!("at 100 {d}"),
            a.len() - 1,
            &format!("sight in here on a 100 {d} range"),
        ));
        rows.push(row("MPBR", 3, &format!("falls through -{half} {unit}")));
        out += &aligned(&rows);
        Ok(out)
    })
}

pub fn events(recipe: &Recipe) -> Result<String, String> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let d = system.distance();
    let mut plan = Plan {
        name: "events",
        asks: crossing_asks(system),
        ..Default::default()
    };
    for at in ["transonic", "subsonic"] {
        plan.asks.push(format!("distance {d} at {at}"));
        plan.asks.push(format!("time s at {at}"));
    }
    if recipe.explain {
        return Ok(explain(inputs, &plan));
    }
    solved(inputs, &plan, |run| {
        let mut out = report::table_summary(run.spec, run.built, run.solution);
        let (mut rows, note) = crossings(system, &run.answers[..4]);
        let muzzle = run
            .solution
            .shot()
            .and_then(|s| s.fly()?.advance_to(backsight_core::Event::Time(0.0)))
            .map_err(report::error)?;
        for (label, i, mach) in [
            ("transonic (mach 1.2)", 4, 1.2),
            ("subsonic (mach 1.0)", 6, 1.0),
        ] {
            let (value, rest) = run.answers[i].0.format(&run.answers[i].1);
            let note = match run.answers[i].1 {
                // More flight time would not help a bullet that starts slower.
                Answer::Never if muzzle.mach <= mach => {
                    format!("starts below it, at mach {}", fixed(muzzle.mach, 2))
                }
                Answer::Never => "not within settings.max_time".into(),
                _ => {
                    let (t, _) = run.answers[i + 1].0.format(&run.answers[i + 1].1);
                    format!("after {t} s")
                }
            };
            rows.push((label.to_string(), value, rest, note));
        }
        out += &aligned(&rows);
        if !note.is_empty() {
            out += "\n";
            out += &note;
        }
        Ok(out)
    })
}

pub fn fit(recipe: &Recipe, key: Key) -> Result<String, String> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let (spec, _) = facts(inputs)?;
    let plan = Plan {
        name: "fit",
        free: vec![key.path().to_string()],
        ..Default::default()
    };
    if recipe.explain {
        return Ok(explain(inputs, &plan));
    }
    if spec.observations.is_empty() {
        return Err(format!(
            "fitting {} needs observations\n  give drops, velocities or times in [[observe]] blocks",
            key.path()
        ));
    }
    let quantity = match key {
        Key::Bc => Quantity::BallisticCoefficientKgM2,
        _ => Quantity::MuzzleVelocityMps,
    };
    let before = spec.given.get(&key).cloned();
    solved(inputs, &plan, |run| {
        let mut out = report::solve(system, run.spec, run.built, run.solution);
        let fitted = run
            .solution
            .estimates()
            .iter()
            .find(|e| e.quantity == quantity)
            .expect("the fitted quantity is unknown");
        let shown = report::format_quantity(system, quantity, fitted.value, Some(fitted.sigma));
        out += &format!("\n  fitted       {} {shown}\n", build::name_of(quantity));
        if let Some(e) = before {
            let was = e.number();
            // Both are uncertain when the given value was a prior.
            let spread = fitted.sigma.hypot(was.sigma.unwrap_or(0.0));
            let apart = (fitted.value - was.si).abs() / spread;
            out += &format!(
                "  given        \"{}\" ({}), {}σ apart\n",
                e.text,
                e.source,
                fixed(apart, 1)
            );
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_doubtful_fits_fail_the_strict_check() {
        assert!(fails_check(Status::Inconsistent));
        assert!(fails_check(Status::WeaklyDetermined));
        for good in [Status::Determined, Status::Overdetermined] {
            assert!(!fails_check(good), "{good:?}");
        }
        // Distinct from an error (1) and a usage mistake (2, from clap).
        assert_eq!(FAILED_CHECK_STATUS, 3);
    }
}
