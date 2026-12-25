// SPDX-License-Identifier: GPL-3.0-or-later
//! Questions that solve for an input: `"wind.from_right mph where right=2in
//! at 1000yd"`.
//!
//! The input is freed, the condition is added as an exact constraint, and the
//! problem is solved again. A condition can hold for several values of the
//! input (a low and a high launch angle), so the input's whole valid range is
//! scanned first, with everything else at its solved value, and each change
//! of side is then solved for on its own. The uncertainty of each solution
//! comes from the other inputs' uncertainties.
use crate::Inputs;
use crate::ask::{Answer, Ask, Asked, Found, Query, Solutions, key_quantity};
use crate::build::{self, Label, QUANTITIES, event, measure};
use crate::commands::{Plan, changes};
use crate::input::{self, Key, Source};
use crate::report::{self, describe_at};
use crate::units::{plain, to_unit};
use backsight_core::{Error, Observation, Quantity, Solution, Status};

/// Points in the scan of an input's range.
const SCAN: usize = 64;

/// How much tighter than its default uncertainty the condition is held:
/// tight enough to be exact, loose enough to keep the solver well
/// conditioned.
const EXACT: f64 = 1e-3;

/// The values to try for a quantity, across its valid range.
fn grid(q: Quantity) -> Vec<f64> {
    let (lo, hi) = q.valid_range();
    (0..SCAN)
        .map(|i| {
            let f = (i as f64 + 0.5) / SCAN as f64;
            // A BC spans orders of magnitude.
            if q == Quantity::BallisticCoefficientKgM2 {
                lo * (hi / lo).powf(f)
            } else {
                lo + (hi - lo) * f
            }
        })
        .collect()
}

/// Answers a question about a key, given the solution of the problem as it
/// stands.
pub fn answer(
    inputs: &Inputs,
    plan: &Plan,
    ask: &Ask,
    base: &Solution<f64>,
) -> Result<Answer, String> {
    let (Asked::Key(key), Query::Inverse { condition, at }) = (ask.asked, ask.query) else {
        unreachable!("only questions about keys are answered here");
    };
    let (q, sign) = key_quantity(key).expect("checked when parsed");
    let fail = |e: String| format!("--ask \"{}\": {e}", ask.text);

    // The key becomes unknown. A launch angle replaces the part of the zero
    // that fixes it, as moving the zero does.
    let mut plan = plan.clone();
    plan.free.push(key.path().to_string());
    match key {
        Key::Elevation => plan.drop.push("rifle.zero.height".into()),
        Key::Azimuth => plan.drop.push("rifle.zero.windage".into()),
        _ => {}
    }
    // A value of the key given with --set is replaced by the search.
    let mut inputs = inputs.clone();
    inputs
        .set
        .retain(|s| s.split_once('=').map_or(s.as_str(), |(k, _)| k).trim() != key.path());
    let spec = input::gather(&inputs.files, &changes(&inputs, &plan))?;
    let mut built = build::build(&spec)?;
    let mut exact = Observation::new(event(at), measure(condition.observed), condition.value);
    exact.sigma = Some(exact.default_sigma() * EXACT);
    built.observations.push(exact);
    built.labels.push(Label {
        observed: condition.observed,
        at,
        zero: false,
        text: format!("\"{}\"", ask.text),
        source: Source::Flag("--ask".into()),
    });
    let index = built
        .unknowns
        .iter()
        .position(|u| u.quantity == q)
        .expect("the key was freed");

    // Scan the key's range, with everything else as solved.
    let mut probe = built.clone();
    for other in QUANTITIES {
        if let Ok(v) = base.value(other) {
            probe.set_value(other, v);
        }
    }
    let mut eval = |v: f64| -> Result<Option<f64>, String> {
        probe.set_value(q, v);
        match probe
            .problem()
            .model(event(at), measure(condition.observed))
        {
            Ok(m) if m.is_finite() => Ok(Some(m - condition.value)),
            Ok(_) | Err(Error::NotReached) | Err(Error::InvalidInput(_)) => Ok(None),
            Err(e) => Err(fail(report::error(e))),
        }
    };
    let values = grid(q);
    let gaps: Vec<Option<f64>> = values.iter().map(|&v| eval(v)).collect::<Result<_, _>>()?;

    // Where the point stops being reached, a solution can sit just inside,
    // as the high arc does next to angles too steep to get there: find the
    // last value that reaches it, and look there too.
    let mut points: Vec<(f64, Option<f64>)> =
        values.iter().copied().zip(gaps.iter().copied()).collect();
    for i in 0..SCAN - 1 {
        let (mut good, mut bad) = match (gaps[i], gaps[i + 1]) {
            (Some(_), None) => (values[i], values[i + 1]),
            (None, Some(_)) => (values[i + 1], values[i]),
            _ => continue,
        };
        let mut last = None;
        for _ in 0..30 {
            let mid = (good + bad) / 2.0;
            match eval(mid)? {
                Some(g) => {
                    good = mid;
                    last = Some(g);
                }
                None => bad = mid,
            }
        }
        if let Some(g) = last {
            points.push((good, Some(g)));
        }
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut brackets = Vec::new();
    for (i, &(v, g)) in points.iter().enumerate() {
        let next = points.get(i + 1).copied();
        match (g, next) {
            (Some(0.0), _) => brackets.push((v, v, 0.0)),
            (Some(a), Some((w, Some(b)))) if (a < 0.0) != (b < 0.0) && b != 0.0 => {
                brackets.push((v, w, a))
            }
            _ => {}
        }
    }

    let mut out = Solutions::default();
    let shown = |v: f64| plain(round(to_unit(sign * v, &ask.unit)));
    for (lo, hi, below) in brackets {
        // Narrow the bracket by halving, with everything else held, then
        // solve from there with every unknown free.
        let (mut a, mut b) = (lo, hi);
        for _ in 0..60 {
            let mid = (a + b) / 2.0;
            if !(mid > a && mid < b) {
                break;
            }
            match eval(mid)? {
                Some(g) if g != 0.0 && (g < 0.0) == (below < 0.0) => a = mid,
                Some(_) => b = mid,
                None => break,
            }
        }
        let held = (a + b) / 2.0;
        let mut attempt = built.clone();
        attempt.unknowns[index].guess = Some(held);
        let solution = match attempt.problem().solve() {
            Ok(s) => s,
            Err(e) => {
                out.found.push(Found {
                    label: String::new(),
                    value: sign * held,
                    sigma: f64::NAN,
                    weak: false,
                });
                out.notes.push(format!(
                    "{} {} holds with the other inputs as solved, but solving for them together \
                     failed ({}), so it has no uncertainty",
                    shown(held),
                    report::unit_label(&ask.unit),
                    report::error(e)
                ));
                continue;
            }
        };
        let estimate = solution.estimates()[index];
        match solution.status() {
            Status::Underdetermined => {
                return Err(fail(format!(
                    "the condition does not fix {}: other unknowns can make up for it",
                    key.path()
                )));
            }
            Status::Inconsistent => {
                out.notes.push(format!(
                    "the solution near {} does not fit the other constraints",
                    shown(estimate.value)
                ));
                continue;
            }
            _ => {}
        }
        let tolerance = (hi - lo).abs().max(held.abs() * 1e-9);
        if out
            .found
            .iter()
            .any(|f| (f.value - sign * estimate.value).abs() <= tolerance)
        {
            continue;
        }
        out.found.push(Found {
            label: String::new(),
            value: sign * estimate.value,
            sigma: estimate.sigma,
            weak: estimate.weak,
        });
    }
    out.found
        .sort_by(|a, b| (sign * a.value).total_cmp(&(sign * b.value)));
    if out.found.len() > 1 {
        let n = out.found.len();
        for (i, f) in out.found.iter_mut().enumerate() {
            f.label = format!("{} of {n}", i + 1);
        }
    }

    // Say what was searched, and what the condition's measure did instead
    // if it never held.
    let reached: Vec<usize> = (0..SCAN).filter(|&i| gaps[i].is_some()).collect();
    let unit = report::unit_label(&ask.unit);
    let at_text = describe_at(at);
    match (reached.first(), reached.last()) {
        (Some(&first), Some(&last)) => {
            let (mut a, mut b) = (values[first], values[last]);
            if sign < 0.0 {
                (a, b) = (b, a);
            }
            let (a, b) = (shown(a), shown(b));
            let mut note = format!("searched {} from {a} to {b} {unit}", key.path());
            if reached.len() < SCAN {
                note += &format!(
                    "; for {} of {SCAN} values tried the bullet does not reach {at_text} \
                     within settings.max_time",
                    SCAN - reached.len()
                );
            }
            if out.found.is_empty() {
                let m = |g: f64| crate::ask::value_text(g + condition.value, condition.unit);
                let seen: Vec<f64> = reached.iter().filter_map(|&i| gaps[i]).collect();
                let min = seen.iter().copied().fold(f64::INFINITY, f64::min);
                let max = seen.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                out.notes.push(format!(
                    "the {} at {at_text} stayed between {} and {} as {} went from {a} to {b} {unit}",
                    crate::ask::noun(condition.observed),
                    m(min),
                    m(max),
                    key.path()
                ));
            }
            out.notes.push(note);
        }
        _ => out.notes.push(format!(
            "for no value of {} does the bullet reach {at_text} within settings.max_time",
            key.path()
        )),
    }
    Ok(Answer::Set(out))
}

/// Rounds to a few significant figures, for notes.
fn round(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let scale = 10f64.powi(2 - x.abs().log10().floor() as i32);
    (x * scale).round() / scale
}
