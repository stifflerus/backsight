// SPDX-License-Identifier: GPL-3.0-or-later
//! Questions about the solved trajectory.
//!
//! - `"distance yd at far zero"`: a measure at a point.
//! - `"distance yd where energy=1000ft-lb"`: a measure at every point where
//!   a condition holds.
//! - `"wind.from_right mph where right=2in at 1000yd"`: the value of an input
//!   that makes a condition hold at a point, found in a shot of its own.
//!
//! The second is answered with every solution, which may be none.
use crate::build::{event, measure};
use crate::input::{At, Condition, Key, Kind, OBSERVED, Observed, split_at_word};
use crate::report::{self, System, fixed, places};
use crate::units::{self, to_unit, to_unit_difference};
use backsight_core::{Crossing, Direction, Error, Prediction, Quantity, Solution};

/// Most crossings reported for one question.
const MAX_CROSSINGS: usize = 16;

/// What a question asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// A measure of the trajectory.
    Measure(Observed),
    /// An input, found by solving.
    Key(Key),
}

/// Where a question asks it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Query {
    /// At one point.
    At(At),
    /// At every point where a condition holds.
    Where(Condition),
    /// The input values that make a condition hold at a point.
    Inverse { condition: Condition, at: At },
}

/// One question.
#[derive(Clone, Debug)]
pub struct Ask {
    pub asked: Asked,
    pub unit: String,
    pub query: Query,
    /// The question as written.
    pub text: String,
    /// The shot it asks about: 0 for the first.
    pub shot: usize,
    /// What that shot is called: empty for the first.
    pub shot_name: String,
}

/// One solution of a question with a set of solutions, in SI.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// What tells it apart, such as "rising"; may be empty.
    pub label: String,
    pub value: f64,
    /// 1σ: infinite if it depends on something free.
    pub sigma: f64,
    /// The free unknowns it depends on.
    pub free: Vec<Quantity>,
}

/// Every solution of a question, and notes on them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solutions {
    pub found: Vec<Found>,
    /// Whether there may be solutions that were not found.
    pub maybe_more: bool,
    /// Lines to print after them: why there are none, how they were found.
    pub notes: Vec<String>,
}

/// The answer to a question, in SI.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// A value and its 1σ uncertainty: infinite if it depends on the free
    /// unknowns listed.
    Value {
        value: f64,
        sigma: f64,
        free: Vec<Quantity>,
    },
    /// The point never happens in the flight, followed for this many seconds:
    /// `settings.max_time`.
    Never(f64),
    /// Every solution: none, one or several.
    Set(Solutions),
}

impl Answer {
    /// The free unknowns it depends on: none if the facts determine it.
    pub fn free(&self) -> Vec<Quantity> {
        match self {
            Answer::Value { free, .. } => free.clone(),
            Answer::Never(_) => Vec::new(),
            Answer::Set(s) => {
                let mut all: Vec<Quantity> = Vec::new();
                for q in s.found.iter().flat_map(|f| &f.free) {
                    if !all.contains(q) {
                        all.push(*q);
                    }
                }
                all
            }
        }
    }
}

/// The free unknowns a prediction depends on.
pub fn free_of(s: &Solution<f64>, p: &Prediction<f64>) -> Vec<Quantity> {
    s.estimates()
        .iter()
        .zip(p.free)
        .filter(|&(_, free)| free)
        .map(|(e, _)| e.quantity)
        .collect()
}

/// The keys that can be asked for, and the quantity each is, with the sign
/// that turns the quantity into the key's value.
pub fn key_quantity(key: Key) -> Option<(Quantity, f64)> {
    Some(match key {
        Key::Velocity => (Quantity::MuzzleVelocityMps, 1.0),
        Key::Bc => (Quantity::BallisticCoefficientKgM2, 1.0),
        Key::Elevation => (Quantity::ElevationRad, 1.0),
        Key::Azimuth => (Quantity::AzimuthRad, 1.0),
        Key::SightHeight => (Quantity::SightHeightM, 1.0),
        Key::LookAngle => (Quantity::LookAngleRad, 1.0),
        Key::Temperature => (Quantity::TemperatureK, 1.0),
        Key::StationPressure => (Quantity::StationPressurePa, 1.0),
        Key::Humidity => (Quantity::Humidity, 1.0),
        // Both are named by where the wind comes from: the opposite of the
        // solver's crosswind and tailwind.
        Key::WindFromRight => (Quantity::CrosswindMps, -1.0),
        Key::WindHead => (Quantity::TailwindMps, -1.0),
        _ => return None,
    })
}

impl Ask {
    /// Reads `"MEASURE [UNIT] at WHERE"`, `"MEASURE [UNIT] where CONDITION"`
    /// or `"KEY [UNIT] where CONDITION at WHERE"`.
    pub fn parse(text: &str, system: System) -> Result<Ask, String> {
        let usage = || {
            format!(
                "--ask \"{text}\": write a question as one of\n  \
                 MEASURE [UNIT] at WHERE, like \"distance yd at far zero\"\n  \
                 MEASURE [UNIT] where CONDITION, like \"distance yd where energy=1000ft-lb\"\n  \
                 KEY [UNIT] where CONDITION at WHERE,\n    \
                 like \"wind.from_right mph where right=2in at 1000yd\""
            )
        };
        let fail = |e: String| format!("--ask \"{text}\": {e}");
        let (what, condition, at) = match split_where(text) {
            Some((what, rest)) => match split_at_word(rest) {
                Some((c, at)) => (what, Some(c), Some(at)),
                None => (what, Some(rest), None),
            },
            None => {
                let (what, at) = split_at_word(text).ok_or_else(usage)?;
                (what, None, Some(at))
            }
        };
        let mut words = what.split_whitespace();
        let name = words.next().ok_or_else(usage)?.to_lowercase();
        let unit = words.next();
        if words.next().is_some() {
            return Err(usage());
        }
        let asked = if name.contains('.') {
            let key = Key::from_path(&name).ok_or_else(|| {
                fail(format!(
                    "unknown key {name}; the keys that can be asked for are {}",
                    askable()
                ))
            })?;
            Self::check_key(key).map_err(fail)?;
            Asked::Key(key)
        } else {
            Asked::Measure(Observed::from_name(&name).ok_or_else(|| {
                let names: Vec<_> = OBSERVED.iter().map(|o| o.name()).collect();
                fail(format!(
                    "unknown measure \"{name}\"; the measures are {}, or a key such as \
                     wind.from_right",
                    names.join(", ")
                ))
            })?)
        };
        let unit = match (asked, unit) {
            (Asked::Measure(Observed::Mach), None) => String::new(),
            (Asked::Measure(Observed::Mach), Some(u)) => {
                return Err(fail(format!("a Mach number has no unit, not {u}")));
            }
            (Asked::Measure(o), None) => system.observed_unit(o).0.to_string(),
            (Asked::Measure(o), Some(u)) => {
                units::check_unit(u, o.dim()).map_err(fail)?;
                canonical(u)
            }
            (Asked::Key(k), None) => {
                let (q, _) = key_quantity(k).expect("checked");
                system.unit(q).0.to_string()
            }
            (Asked::Key(k), Some(u)) => {
                if let Kind::Number(dim) = k.kind() {
                    units::check_unit(u, dim).map_err(fail)?;
                }
                canonical(u)
            }
        };
        let condition = match condition {
            None => None,
            Some(c) => Some(match Condition::parse(c) {
                Some(parsed) => parsed.map_err(fail)?,
                None => {
                    let names: Vec<_> = OBSERVED.iter().map(|o| o.name()).collect();
                    return Err(fail(format!(
                        "\"{}\" is not a condition: write MEASURE=VALUE, like energy=1000ft-lb, \
                         with a measure from {}",
                        c.trim(),
                        names.join(", ")
                    )));
                }
            }),
        };
        let at = at.map(|a| At::parse(a).map_err(fail)).transpose()?;
        let query = match (asked, condition, at) {
            (_, None, Some(at)) => {
                if let Asked::Key(k) = asked {
                    return Err(fail(format!(
                        "{} is an input: ask for it where a condition holds, like \
                         \"{} where right=2in at 1000yd\"",
                        k.path(),
                        k.path()
                    )));
                }
                Query::At(at)
            }
            (Asked::Measure(_), Some(c), None) => Query::Where(c),
            (Asked::Measure(o), Some(_), Some(_)) => {
                return Err(fail(format!(
                    "the {} where a condition holds needs no \"at\": the condition is the \
                     place. To solve for an input, ask for a key, like wind.from_right",
                    o.name()
                )));
            }
            (Asked::Key(k), Some(_), None) => {
                return Err(fail(format!(
                    "say where the condition holds, like \"{} where right=2in at 1000yd\"",
                    k.path()
                )));
            }
            (Asked::Key(_), Some(condition), Some(at)) => {
                if matches!(at, At::Crossing(c) if c.observed == condition.observed) {
                    return Err(fail(
                        "the condition measures what the place is defined by, which says nothing"
                            .into(),
                    ));
                }
                Query::Inverse { condition, at }
            }
            (_, None, None) => return Err(usage()),
        };
        Ok(Ask {
            asked,
            unit,
            query,
            text: text.trim().to_string(),
            shot: 0,
            shot_name: String::new(),
        })
    }

    /// Refuses keys that cannot be solved for, saying what to ask instead.
    fn check_key(key: Key) -> Result<(), String> {
        match key {
            Key::WindSpeed | Key::WindFrom => Err(format!(
                "{} cannot be solved for yet, because the wind is solved by its parts: \
                 ask for wind.from_right or wind.head",
                key.path()
            )),
            Key::SeaLevelPressure => {
                Err("the solver finds the actual pressure: ask for weather.station_pressure".into())
            }
            k if key_quantity(k).is_some() => Ok(()),
            k => Err(format!(
                "{} is not something the solver can find; the keys that can be asked for are {}",
                k.path(),
                askable()
            )),
        }
    }

    /// The error for a solver failure while answering.
    fn error(&self, e: Error) -> String {
        match e {
            Error::InvalidInput("angle observed at the muzzle") => format!(
                "\"{}\": an angle to dial is not defined at the muzzle",
                self.text
            ),
            e => report::error(e),
        }
    }

    /// Answers a question from a solved problem. A question about an input
    /// is answered in its own shot, which changes that input and holds the
    /// condition: `shot`, as [`crate::commands::solved`] adds it.
    pub fn answer(&self, s: &Solution<f64>) -> Result<Answer, String> {
        let o = match self.asked {
            Asked::Measure(o) => o,
            Asked::Key(key) => {
                let (q, sign) = key_quantity(key).expect("checked when parsed");
                let e = s
                    .estimate_in(self.shot, q)
                    .expect("the question's shot changes its input");
                let free = if e.is_free() {
                    let all = s.estimates().iter().filter(|e| e.is_free());
                    all.map(|e| e.quantity).collect()
                } else {
                    Vec::new()
                };
                return Ok(Answer::Value {
                    value: sign * e.value,
                    sigma: e.sigma,
                    free,
                });
            }
        };
        match self.query {
            Query::At(at) => match s.predict_in(self.shot, event(at), measure(o)) {
                Ok(p) => Ok(Answer::Value {
                    value: p.value,
                    sigma: p.sigma,
                    free: free_of(s, &p),
                }),
                Err(Error::NotReached) => {
                    let shot = s.shot_in(self.shot).map_err(|e| self.error(e))?;
                    Ok(Answer::Never(shot.max_time_s))
                }
                Err(e) => Err(self.error(e)),
            },
            Query::Where(c) => self.crossings(s, o, c),
            Query::Inverse { .. } => unreachable!("an inverse question asks for a key"),
        }
    }

    /// Every place where a condition holds.
    fn crossings(&self, s: &Solution<f64>, o: Observed, c: Condition) -> Result<Answer, String> {
        let blank = Crossing {
            direction: Direction::Either,
            prediction: Prediction {
                value: 0.0,
                sigma: 0.0,
                free: [false; backsight_core::problem::MAX_UNKNOWNS],
            },
        };
        let mut all = [blank; MAX_CROSSINGS];
        let found = s
            .crossings_in(
                self.shot,
                measure(c.observed),
                c.value,
                measure(o),
                &mut all,
            )
            .map_err(|e| self.error(e))?;
        let crossed = &all[..found.count];
        let mut out = Solutions {
            maybe_more: !found.complete,
            ..Default::default()
        };
        for x in crossed {
            if c.direction != Direction::Either && x.direction != c.direction {
                continue;
            }
            out.found.push(Found {
                label: way(x.direction).into(),
                value: x.prediction.value,
                sigma: x.prediction.sigma,
                free: free_of(s, &x.prediction),
            });
        }
        let name = noun(c.observed);
        if !found.complete {
            out.notes.push(format!(
                "only the first {MAX_CROSSINGS} crossings are shown; there are more"
            ));
        } else if out.found.is_empty() && !crossed.is_empty() {
            out.notes.push(format!(
                "the {name} passes {} {} but never {}",
                value_text(c.value, c.unit),
                match crossed.len() {
                    1 => "once".to_string(),
                    n => format!("{n} times"),
                },
                way(c.direction)
            ));
        } else if crossed.is_empty() {
            let e = s
                .extent_in(self.shot, measure(c.observed))
                .map_err(|e| self.error(e))?;
            let v = |x: f64| value_text(x, c.unit);
            let (first, last, min, max) = (v(e.first), v(e.last), v(e.min), v(e.max));
            let range = if min == max {
                format!("stayed at {min}")
            } else if (first == min && last == max) || (first == max && last == min) {
                format!("ran from {first} to {last}")
            } else {
                format!("ran from {first} to {last}, staying between {min} and {max}")
            };
            out.notes.push(format!(
                "the {} {range} in {}",
                noun(c.observed),
                report::flight_limit((e.end_time_s * 10.0).round() / 10.0)
            ));
        }
        Ok(Answer::Set(out))
    }

    /// What the question is about, as the subject of a fact line:
    /// `velocity at 800yd`, `moved: distance at far zero`, or for a place
    /// where a condition holds, `distance at energy=1000ft-lb falling`
    /// with the way it was passing.
    pub fn subject(&self, way: Direction) -> String {
        let words = match (self.asked, self.query) {
            (Asked::Measure(o), Query::At(at)) => {
                format!("{} at {}", o.name(), report::at_text(at))
            }
            (Asked::Measure(o), Query::Where(c)) => {
                let way = if c.direction == Direction::Either {
                    way
                } else {
                    c.direction
                };
                format!("{} at {}", o.name(), report::condition_text(c, way))
            }
            (Asked::Key(k), _) => k.path().to_string(),
            (Asked::Measure(_), Query::Inverse { .. }) => unreachable!("an inverse asks a key"),
        };
        if self.shot_name.is_empty() {
            words
        } else {
            format!("{}: {words}", self.shot_name)
        }
    }

    /// A value in this question's unit, as a fact line writes it: the value
    /// against its unit, and its uncertainty in the same unit.
    pub fn fact_value(&self, value: f64, sigma: f64) -> (String, String) {
        let p = if self.unit.is_empty() {
            2
        } else {
            places(&self.unit)
        };
        let shown = if self.unit.is_empty() {
            fixed(value, p)
        } else {
            crate::lines::with_unit(&fixed(to_unit(value, &self.unit), p), &self.unit)
        };
        let spread = if self.unit.is_empty() {
            sigma
        } else {
            to_unit_difference(sigma, &self.unit)
        };
        // An uncertainty too small for the value's decimals gets one more.
        let q = if spread > 0.0 && fixed(spread, p).trim_matches(['0', '.']).is_empty() {
            p + 1
        } else {
            p
        };
        (shown, fixed(spread, q))
    }

    /// The answer as fact lines: one for a value, one for each solution of a
    /// set, and `none` where there is none, with why as a comment. Notes on
    /// a set go to standard error, in `notes`.
    pub fn lines(&self, answer: &Answer, notes: &mut Vec<String>) -> String {
        use crate::lines::fact;
        match answer {
            Answer::Value { value, sigma, .. } => {
                let (v, s) = self.fact_value(*value, *sigma);
                // A shot of its own answers an input: say which question.
                let said = match self.asked {
                    Asked::Key(_) => self.text.as_str(),
                    Asked::Measure(_) => "",
                };
                fact(&self.subject(Direction::Either), &v, Some(&s), said)
            }
            Answer::Never(t) => fact(
                &self.subject(Direction::Either),
                "none",
                None,
                &report::not_reached(*t),
            ),
            Answer::Set(set) => {
                let mut out = String::new();
                for f in &set.found {
                    let way = match f.label.as_str() {
                        "rising" => Direction::Rising,
                        "falling" => Direction::Falling,
                        _ => Direction::Either,
                    };
                    let (v, s) = self.fact_value(f.value, f.sigma);
                    out += &fact(&self.subject(way), &v, Some(&s), "");
                }
                let mut why = set.notes.iter();
                if set.found.is_empty() {
                    let first = why.next().map_or("", String::as_str);
                    out += &fact(&self.subject(Direction::Either), "none", None, first);
                }
                for n in why {
                    notes.push(format!("\"{}\": {n}", self.text));
                }
                out
            }
        }
    }
}

/// Splits a question at its first " where ", in any case.
fn split_where(text: &str) -> Option<(&str, &str)> {
    let i = text.to_ascii_lowercase().find(" where ")?;
    Some((&text[..i], &text[i + 7..]))
}

/// A unit by its usual name, however it was written: "YD" is "yd".
fn canonical(u: &str) -> String {
    units::unit_of(&format!("1{u}")).unwrap_or(u).to_string()
}

/// What a measure is called in a sentence.
pub fn noun(o: Observed) -> &'static str {
    match o {
        Observed::Elevation => "elevation to dial",
        Observed::Windage => "windage to dial",
        Observed::Right => "distance right",
        Observed::Mach => "Mach number",
        o => o.name(),
    }
}

/// The keys that can be asked for, by name.
pub fn askable() -> String {
    let names: Vec<_> = crate::input::KEYS
        .iter()
        .filter(|&&k| key_quantity(k).is_some())
        .map(|k| k.path())
        .collect();
    names.join(", ")
}

fn way(d: Direction) -> &'static str {
    match d {
        Direction::Rising => "rising",
        Direction::Falling => "falling",
        Direction::Either => "",
    }
}

/// A value in a unit as written, for notes: "412 ft-lb", "1.61".
pub fn value_text(si: f64, unit: &str) -> String {
    if unit.is_empty() {
        return fixed(si, 2);
    }
    format!(
        "{} {}",
        fixed(to_unit(si, unit), places(unit)),
        report::unit_label(unit)
    )
}

/// The value of an answer in a unit, or None if it is not a single value.
pub fn value_in(answer: &Answer, unit: &str) -> Option<(f64, f64)> {
    match answer {
        Answer::Value { value, sigma, .. } => {
            Some((to_unit(*value, unit), to_unit_difference(*sigma, unit)))
        }
        _ => None,
    }
}
