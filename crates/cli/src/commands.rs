// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands that are recipes on `solve`.
//!
//! Each one adds constraints, removes some and asks questions: nothing that
//! `solve` cannot do. A [`Plan`] holds the recipe, so that `--explain` can
//! print the `solve` command it stands for.
use crate::ask::{Answer, Ask, Asked, value_in};
use crate::build::{self, Built};
use crate::failure::Failure;
use crate::input::{self, Changes, Key, ObservationIn, ShotIn, Source, Spec, split_shot};
use crate::report::{self, Row, System, Units, aligned, aligned_groups, fixed};
use crate::units::{self, Dim};
use crate::{Inputs, Recipe};
use backsight_core::{Quantity, Solution};

/// What a command adds to the user's inputs.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The command's name, shown as the source of what it adds.
    pub name: &'static str,
    pub set: Vec<String>,
    pub free: Vec<String>,
    pub drop: Vec<String>,
    pub observe: Vec<String>,
    pub shots: Vec<String>,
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
    let from = |list: &[String], name: &str| -> Vec<(String, String)> {
        list.iter().map(|o| (o.clone(), name.to_string())).collect()
    };
    let mut shots = from(&inputs.shot, "--shot");
    shots.extend(from(&plan.shots, plan.name));
    Changes {
        shots,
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

/// Reads, builds and solves, answers the plan's questions, insists that no
/// answer depends on anything free, and hands everything to `f`.
pub fn solved<T>(
    inputs: &Inputs,
    plan: &Plan,
    f: impl FnOnce(Run) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let mut spec = input::gather(&inputs.files, &changes(inputs, plan))?;
    let asks = plan
        .asks
        .iter()
        .map(|a| ask_in(&mut spec, a, inputs.system()))
        .collect::<Result<Vec<_>, _>>()?;
    let built = build::build(&spec)?;
    let problem = built.problem();
    let solution = problem
        .solve()
        .map_err(|e| report::no_solution(inputs.system(), &built, e))?;
    let mut answers = Vec::new();
    for a in asks {
        let answer = a.answer(&solution)?;
        answers.push((a, answer));
    }
    let source = if plan.name.is_empty() {
        "--ask"
    } else {
        plan.name
    };
    let free: Vec<(String, Vec<Quantity>)> = answers
        .iter()
        .map(|(a, answer)| (format!("\"{}\" ({source})", a.text), answer.free()))
        .filter(|(_, free)| !free.is_empty())
        .collect();
    if !free.is_empty() {
        return Err(report::free(&spec, &free));
    }
    f(Run {
        spec: &spec,
        built: &built,
        solution: &solution,
        answers,
    })
}

/// Reads a question, about the first shot or one a `NAME:` prefix names.
/// A question about an input where a condition holds is a shot of its own:
/// one that changes the input and in which the condition holds exactly. It
/// is added to `spec`, and the answer is the input's value in that shot.
fn ask_in(spec: &mut Spec, text: &str, system: System) -> Result<Ask, String> {
    let (name, rest) = split_shot(text);
    let shot = spec.shot_index(name, text)?;
    let mut ask = Ask::parse(rest, system)?;
    ask.text = text.trim().to_string();
    ask.shot = shot;
    ask.shot_name = name.unwrap_or_default().to_string();
    let (Asked::Key(key), crate::ask::Query::Inverse { condition, at }) = (ask.asked, ask.query)
    else {
        return Ok(ask);
    };
    if shot != 0 {
        return Err(format!(
            "--ask \"{}\": an input where a condition holds is asked of the first shot; \
             for another, give the shot the condition with --observe and change the input \
             with --shot",
            ask.text
        ));
    }
    let name = (1..)
        .map(|n| format!("ask{n}"))
        .find(|n| spec.shots.iter().all(|s| &s.name != n))
        .expect("some name is free");
    spec.shots.push(ShotIn {
        name,
        changes: vec![key],
        source: Source::Flag("--ask".into()),
    });
    ask.shot = spec.shots.len();
    spec.observations.push(ObservationIn {
        at,
        observed: condition.observed,
        value: units::Value {
            si: condition.value,
            sigma: Some(0.0),
        },
        text: ask.text.clone(),
        source: Source::Flag("--ask".into()),
        shot: ask.shot,
    });
    Ok(ask)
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
    let shots: Vec<String> = c.shots.into_iter().map(|(s, _)| s).collect();
    option("--shot", &shots);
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
    let row = |label: &str, (ask, answer): &(Ask, Answer), note: &str| ask.row(label, answer, note);
    match top {
        Some((height, spread)) if height > 0.0 => {
            let doubtful = height < 2.0 * spread;
            let mut near = row("near zero", &answered[2], "");
            if doubtful && !matches!(answered[2].1, Answer::Never(_)) {
                near.2 = report::unit_label(&answered[2].0.unit).to_string();
                near.3 = "may not exist; see below".into();
            }
            let places = if height < 1.0 { 2 } else { 1 };
            let rows = vec![
                near,
                row("far zero", &answered[3], ""),
                row(
                    "highest point",
                    &answered[1],
                    &format!("{} {h} above the line of sight", fixed(height, places)),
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

pub fn dope(recipe: &Recipe, distances: &[String]) -> Result<String, Failure> {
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
        if built.mass_given {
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
        let per = if built.mass_given { 8 } else { 7 };
        let mut groups = Vec::new();
        for block in run.answers.chunks(per) {
            let mut rows = Vec::new();
            let angle = |i: usize, up: &str, down: &str| {
                let (ask, answer) = &block[i];
                let shown = value_in(answer, angle).map_or(0.0, |v| v.0);
                let way = if shown < 0.0 { down } else { up };
                // No figure in the other unit where there is no answer.
                let beside = value_in(&block[i + 1].1, other).map_or_else(String::new, |v| {
                    format!("{} {other}", fixed(v.0.abs(), report::places(other)))
                });
                let mut row = ask.row(way, answer, &beside);
                row.1 = row.1.trim_start_matches('-').to_string();
                row
            };
            rows.push(angle(0, "up", "down"));
            rows.push(angle(2, "right", "left"));
            for (label, i) in [("height", 4), ("velocity", 5), ("energy", 7), ("time", 6)] {
                if let Some((ask, answer)) = block.get(i) {
                    rows.push(ask.row(label, answer, ""));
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

/// Questions asked of a named shot.
fn in_shot(name: &str, asks: Vec<String>) -> Vec<String> {
    asks.into_iter().map(|a| format!("{name}: {a}")).collect()
}

pub fn zero(recipe: &Recipe, to: Option<&str>) -> Result<String, Failure> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let (angle, other) = angle_units(system);
    let mut plan = Plan {
        name: "zero",
        asks: crossing_asks(system),
        ..Default::default()
    };
    // A new zero is a second shot, aimed so that the bullet meets the line
    // of sight there; everything else is shared with the first.
    let moved = match to {
        None => None,
        Some(d) => {
            distance_option("--move", d)?;
            let (d, h) = (d.trim(), system.small_length());
            plan.asks.push(format!("elevation {angle} at {d}"));
            plan.asks.push(format!("elevation {other} at {d}"));
            plan.shots
                .push("moved changes rifle.elevation rifle.azimuth".into());
            plan.observe.push(format!("moved: height 0{h}+-0 at {d}"));
            plan.observe.push(format!("moved: right 0{h}+-0 at {d}"));
            plan.asks.extend(in_shot("moved", crossing_asks(system)));
            Some(units::shown(d))
        }
    };
    if recipe.explain {
        return Ok(explain(inputs, &plan));
    }
    solved(inputs, &plan, |run| {
        let mut out = report::table_summary(run.spec, run.built, run.solution);
        match run.spec.given.get(&Key::Zero) {
            Some(z) if !run.spec.drop_zero_height => {
                out += &format!("Zeroed at {} ({})\n", z.text, z.source);
            }
            _ => out += "As given\n",
        }
        out += &crossing_text(system, &run.answers[..4]);
        if let Some(d) = &moved {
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
            out += &crossing_text(system, &run.answers[6..10]);
        }
        Ok(out)
    })
}

pub fn mpbr(recipe: &Recipe, vital: &str) -> Result<String, Failure> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let size = units::parse(vital, Dim::Length).map_err(|e| format!("--vital: {e}"))?;
    if size.sigma.is_some() || size.si <= 0.0 {
        return Err(
            format!("--vital \"{vital}\": give the height of the vital zone, above zero").into(),
        );
    }
    let (number, unit) = units::number_and_unit(vital)?;
    let half = number / 2.0;
    let (_, built) = facts(inputs)?;
    let d = system.distance();
    // The zero for the MPBR is a second shot, aimed so that the highest
    // point is half the vital zone up; everything else is shared.
    let mut asks = vec![
        format!("distance {d} at far zero"),
        format!("distance {d} at near zero"),
        format!("distance {d} at highest"),
        format!("distance {d} at falling to -{half}{unit}"),
    ];
    let sight = built.value(Quantity::SightHeightM);
    let low_start = sight > size.si / 2.0;
    if low_start {
        asks.push(format!("distance {d} at rising to -{half}{unit}"));
    }
    // Most ranges are 100 yd or 100 m: where to put the bullet there for
    // the zero that gives the MPBR.
    asks.push(format!("height {} at 100{d}", system.small_length()));
    let plan = Plan {
        name: "mpbr",
        shots: vec!["mpbr changes rifle.elevation".into()],
        // Met to a thousandth of the zone: exactly enough, and an exact fact
        // here can lead the search astray when much is free.
        observe: vec![format!(
            "mpbr: height {half}{unit}+-{}{unit} at highest",
            half / 1000.0
        )],
        asks: in_shot("mpbr", asks),
        ..Default::default()
    };
    if recipe.explain {
        return Ok(explain(inputs, &plan));
    }
    solved(inputs, &plan, |run| {
        let mut out = format!(
            "mpbr        stays within {half} {unit} of the line of sight out to the MPBR\n"
        );
        out += &report::table_summary(run.spec, run.built, run.solution);
        let a = &run.answers;
        let row = |label: &str, i: usize, note: &str| a[i].0.row(label, &a[i].1, note);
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

pub fn events(recipe: &Recipe) -> Result<String, Failure> {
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
            .and_then(|s| s.fly()?.advance_to(backsight_core::Event::time(0.0)))
            .map_err(|e| Failure::from(report::error(e)))?;
        for (label, i, mach) in [
            ("transonic (mach 1.2)", 4, 1.2),
            ("subsonic (mach 1.0)", 6, 1.0),
        ] {
            let (ask, answer) = &run.answers[i];
            let (time, _) = run.answers[i + 1].0.format(&run.answers[i + 1].1);
            let mut row = ask.row(label, answer, &format!("after {time} s"));
            // More flight time would not help a bullet that starts slower.
            if matches!(answer, Answer::Never(_)) && muzzle.mach <= mach {
                row.3 = format!("starts below it, at mach {}", fixed(muzzle.mach, 2));
            }
            rows.push(row);
        }
        out += &aligned(&rows);
        if !note.is_empty() {
            out += "\n";
            out += &note;
        }
        Ok(out)
    })
}

pub fn fit(recipe: &Recipe, key: Key) -> Result<String, Failure> {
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
        )
        .into());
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
        if fitted.is_free() {
            let what = format!("the fitted {}", build::name_of(quantity));
            let free = run.solution.estimates().iter().filter(|e| e.is_free());
            return Err(report::free(
                run.spec,
                &[(what, free.map(|e| e.quantity).collect())],
            ));
        }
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
