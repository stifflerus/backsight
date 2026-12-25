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
use crate::lines::Printed;
use crate::report::{self, System, Units, fixed};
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
        facts: from(&inputs.fact, "--fact"),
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
pub fn solved(
    inputs: &Inputs,
    plan: &Plan,
    f: impl FnOnce(Run) -> Result<Printed, Failure>,
) -> Result<Printed, Failure> {
    let mut spec = input::gather(&inputs.files, &changes(inputs, plan))?;
    // The command's own questions first, then any the facts ask.
    let given: Vec<String> = spec.asks.iter().map(|(a, _)| a.clone()).collect();
    let asks = plan
        .asks
        .iter()
        .chain(&given)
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
    let mut printed = f(Run {
        spec: &spec,
        built: &built,
        solution: &solution,
        answers,
    })?;
    let mut notes = report::notes_of(&spec, &built);
    notes.append(&mut printed.notes);
    printed.notes = notes;
    Ok(printed)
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
        name: name.clone(),
        changes: vec![key],
        source: Source::Flag("--ask".into()),
    });
    ask.shot = spec.shots.len();
    ask.shot_name = name;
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
        shot_name: ask.shot_name.clone(),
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
    option("--fact", &inputs.fact);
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
/// order [`crossing_notes`] expects.
fn crossing_asks(system: System) -> Vec<String> {
    let (d, h) = (system.distance(), system.small_length());
    vec![
        format!("height {h} at highest"),
        format!("distance {d} at highest"),
        format!("distance {d} at near zero"),
        format!("distance {d} at far zero"),
    ]
}

/// Notes on the crossings: when the highest point is within its own
/// uncertainty of the line of sight, the near zero may not exist at all;
/// when it is below, there are none.
fn crossing_notes(system: System, answered: &[(Ask, Answer)]) -> Vec<String> {
    let h = system.small_length();
    let (ask, answer) = &answered[0];
    let shot = if ask.shot_name.is_empty() {
        String::new()
    } else {
        format!("{}: ", ask.shot_name)
    };
    match value_in(answer, h) {
        Some((height, spread)) if height > 0.0 && height < 2.0 * spread => vec![format!(
            "{shot}the highest point is only {}{h} +- {} above the line of sight, so the \
             bullet may only touch it, and the near zero may not exist; a farther zero \
             gives clear crossings",
            fixed(height, 2),
            fixed(spread, 2)
        )],
        Some((height, _)) if height > 0.0 => Vec::new(),
        _ => vec![format!(
            "{shot}the bullet never rises above the line of sight"
        )],
    }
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

/// What a recipe prints: the counts as a comment, then every answer as fact
/// lines, with a comment on any answer `comments` names by its number.
fn answered(run: &Run, comments: &[(usize, String)]) -> Printed {
    let mut notes = Vec::new();
    let mut out = crate::lines::comment(&report::status_line(run.solution));
    for (i, (ask, answer)) in run.answers.iter().enumerate() {
        let lines = ask.lines(answer, &mut notes);
        match comments.iter().find(|(j, _)| *j == i) {
            Some((_, c)) => {
                for line in lines.lines() {
                    out += &crate::lines::with_comment(line, c);
                }
            }
            None => out += &lines,
        }
    }
    Printed { out, notes }
}

pub fn dope(recipe: &Recipe, distances: &[String]) -> Result<Printed, Failure> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let (_, built) = facts(inputs)?;
    let mut plan = Plan {
        name: "dope",
        ..Default::default()
    };
    let angle = system.angle.unit();
    for d in distances {
        distance_option("--at", d)?;
        let d = d.trim();
        let v = system.observed_unit(input::Observed::Velocity).0;
        plan.asks.extend([
            format!("elevation {angle} at {d}"),
            format!("windage {angle} at {d}"),
            format!("height {} at {d}", system.small_length()),
            format!("velocity {v} at {d}"),
        ]);
        if built.mass_given {
            let e = system.observed_unit(input::Observed::Energy).0;
            plan.asks.push(format!("energy {e} at {d}"));
        }
        plan.asks.push(format!("time s at {d}"));
    }
    if recipe.explain {
        return Ok(explain(inputs, &plan).into());
    }
    solved(inputs, &plan, |run| Ok(answered(&run, &[])))
}

/// Questions asked of a named shot.
fn in_shot(name: &str, asks: Vec<String>) -> Vec<String> {
    asks.into_iter().map(|a| format!("{name}: {a}")).collect()
}

pub fn zero(recipe: &Recipe, to: Option<&str>) -> Result<Printed, Failure> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let mut plan = Plan {
        name: "zero",
        asks: crossing_asks(system),
        ..Default::default()
    };
    // A new zero is a second shot, aimed so that the bullet meets the line
    // of sight there; everything else is shared with the first.
    let moved = to.map(str::trim);
    if let Some(d) = moved {
        distance_option("--move", d)?;
        let h = system.small_length();
        plan.asks
            .push(format!("elevation {} at {d}", system.angle.unit()));
        plan.shots
            .push("moved changes rifle.elevation rifle.azimuth".into());
        plan.observe.push(format!("moved: height 0{h}+-0 at {d}"));
        plan.observe.push(format!("moved: right 0{h}+-0 at {d}"));
        plan.asks.extend(in_shot("moved", crossing_asks(system)));
    }
    if recipe.explain {
        return Ok(explain(inputs, &plan).into());
    }
    solved(inputs, &plan, |run| {
        let dial = moved.map(|d| (4, format!("dial this to move the zero to {d}")));
        let mut printed = answered(&run, &dial.into_iter().collect::<Vec<_>>());
        printed
            .notes
            .extend(crossing_notes(system, &run.answers[..4]));
        if moved.is_some() {
            printed
                .notes
                .extend(crossing_notes(system, &run.answers[5..9]));
        }
        Ok(printed)
    })
}

pub fn mpbr(recipe: &Recipe, vital: &str) -> Result<Printed, Failure> {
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
        // Most ranges are 100 yd or 100 m: where to put the bullet there
        // for the zero that gives the MPBR.
        format!("height {} at 100{d}", system.small_length()),
    ];
    let sight = built.value(Quantity::SightHeightM);
    let low_start = sight > size.si / 2.0;
    if low_start {
        asks.push(format!("distance {d} at rising to -{half}{unit}"));
    }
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
        return Ok(explain(inputs, &plan).into());
    }
    solved(inputs, &plan, |run| {
        let mut comments = vec![
            (0, "set your zero here".to_string()),
            (2, format!("{half}{unit} above the line of sight")),
            (3, "the MPBR".to_string()),
            (4, format!("sight in here on a 100{d} range")),
        ];
        if low_start {
            comments.push((5, "the near limit".to_string()));
        }
        let mut printed = answered(&run, &comments);
        printed.out = crate::lines::comment(&format!(
            "mpbr: within {half}{unit} of the line of sight out to the MPBR"
        )) + &printed.out;
        if !low_start {
            let h = system.small_length();
            printed.notes.push(format!(
                "the near limit is the muzzle: the sight height, {}{h}, is within {half}{unit}",
                fixed(units::to_unit(sight, h), 1)
            ));
        }
        Ok(printed)
    })
}

pub fn events(recipe: &Recipe) -> Result<Printed, Failure> {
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
        return Ok(explain(inputs, &plan).into());
    }
    solved(inputs, &plan, |run| {
        let muzzle = run
            .solution
            .shot()
            .and_then(|s| s.fly()?.advance_to(backsight_core::Event::time(0.0)))
            .map_err(|e| Failure::from(report::error(e)))?;
        // More flight time would not help a bullet that starts slower.
        let mut comments = Vec::new();
        for (i, mach) in [(4, 1.2), (6, 1.0)] {
            if matches!(run.answers[i].1, Answer::Never(_)) && muzzle.mach <= mach {
                let c = format!("starts below it, at mach {}", fixed(muzzle.mach, 2));
                comments.push((i, c.clone()));
                comments.push((i + 1, c));
            }
        }
        let mut printed = answered(&run, &comments);
        printed
            .notes
            .extend(crossing_notes(system, &run.answers[..4]));
        Ok(printed)
    })
}

pub fn fit(recipe: &Recipe, key: Key) -> Result<Printed, Failure> {
    let inputs = &recipe.inputs;
    let system = inputs.system();
    let (spec, _) = facts(inputs)?;
    let plan = Plan {
        name: "fit",
        free: vec![key.path().to_string()],
        ..Default::default()
    };
    if recipe.explain {
        return Ok(explain(inputs, &plan).into());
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
        let mut said = format!("fitted {}", key.path());
        if let Some(e) = before {
            let was = e.number();
            // Both are uncertain when the given value was a prior.
            let spread = fitted.sigma.hypot(was.sigma.unwrap_or(0.0));
            let apart = (fitted.value - was.si).abs() / spread;
            said += &format!(
                "; given \"{}\" ({}), {}σ apart",
                e.text,
                e.source,
                fixed(apart, 1)
            );
        }
        out += &crate::lines::comment(&said);
        Ok(out.into())
    })
}
