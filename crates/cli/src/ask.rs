// SPDX-License-Identifier: GPL-3.0-or-later
//! Questions about the solved trajectory: `"distance yd at far zero"`,
//! `"elevation moa at 600 yd"`, `"mach at 1000 yd"`.
use crate::build::{event, measure};
use crate::input::{At, OBSERVED, Observed};
use crate::report::{self, System, describe_at, fixed, places};
use crate::units::{self, to_unit, to_unit_difference};
use backsight_core::{Error, Solution};

/// What a question asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Measure(Observed),
    Mach,
}

/// One question.
#[derive(Clone, Debug)]
pub struct Ask {
    pub asked: Asked,
    pub unit: String,
    pub at: At,
    /// The question as written.
    pub text: String,
}

/// The answer to a question, in SI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    /// A value and its 1σ uncertainty: infinite if the data does not
    /// determine it, NaN if it has none (a Mach number).
    Value { value: f64, sigma: f64 },
    /// The point never happens, within `settings.max_time`.
    Never,
}

impl Ask {
    /// Reads `"MEASURE [UNIT] at WHERE"`.
    pub fn parse(text: &str, system: System) -> Result<Ask, String> {
        let usage = || {
            format!(
                "--ask \"{text}\": write a question as MEASURE [UNIT] at WHERE\n  \
                 for example \"distance yd at far zero\" or \"elevation moa at 600yd\""
            )
        };
        let (what, at) = crate::input::split_at_word(text).ok_or_else(usage)?;
        let mut words = what.split_whitespace();
        let name = words.next().ok_or_else(usage)?.to_lowercase();
        let unit = words.next();
        if words.next().is_some() {
            return Err(usage());
        }
        let asked = if name == "mach" {
            Asked::Mach
        } else {
            Asked::Measure(Observed::from_name(&name).ok_or_else(|| {
                let names: Vec<_> = OBSERVED.iter().map(|o| o.name()).collect();
                format!(
                    "--ask \"{text}\": unknown measure \"{name}\"; the measures are {}, mach",
                    names.join(", ")
                )
            })?)
        };
        let unit = match (asked, unit) {
            (Asked::Mach, None) => String::new(),
            (Asked::Mach, Some(u)) => {
                return Err(format!(
                    "--ask \"{text}\": a Mach number has no unit, not {u}"
                ));
            }
            (Asked::Measure(o), None) => system.observed_unit(o).0.to_string(),
            (Asked::Measure(o), Some(u)) => {
                units::check_unit(u, o.dim()).map_err(|e| format!("--ask \"{text}\": {e}"))?;
                // Shown by its usual name, however it was written: "YD" is "yd".
                units::unit_of(&format!("1{u}")).unwrap_or(u).to_string()
            }
        };
        let at = At::parse(at).map_err(|e| format!("--ask \"{text}\": {e}"))?;
        Ok(Ask {
            asked,
            unit,
            at,
            text: text.trim().to_string(),
        })
    }

    /// What the question asks, in words: "distance at the far zero".
    pub fn describe(&self) -> String {
        let name = match self.asked {
            Asked::Mach => "mach",
            Asked::Measure(o) => o.name(),
        };
        format!("{name} at {}", describe_at(self.at))
    }

    pub fn needs_mass(&self) -> bool {
        self.asked == Asked::Measure(Observed::Energy)
    }

    /// Answers the question from a solved problem.
    pub fn answer(&self, s: &Solution<f64>) -> Result<Answer, String> {
        let result = match self.asked {
            Asked::Mach => s
                .shot()
                .and_then(|shot| shot.fly())
                .and_then(|mut f| f.advance_to(event(self.at)))
                .map(|sample| Answer::Value {
                    value: sample.mach,
                    sigma: f64::NAN,
                }),
            Asked::Measure(o) => s
                .predict(event(self.at), measure(o))
                .map(|p| Answer::Value {
                    value: p.value,
                    sigma: p.sigma,
                }),
        };
        match result {
            Ok(a) => Ok(a),
            Err(Error::NotReached) => Ok(Answer::Never),
            Err(Error::InvalidInput("angle observed at the muzzle")) => Err(format!(
                "\"{}\": an angle to dial is not defined at the muzzle",
                self.text
            )),
            Err(e) => Err(report::error(e)),
        }
    }

    /// An answer in this question's unit: (value, "unit  ±σ").
    pub fn format(&self, answer: Answer) -> (String, String) {
        match answer {
            Answer::Never => ("none".into(), String::new()),
            Answer::Value { value, sigma } => {
                if self.asked == Asked::Mach {
                    return (fixed(value, 2), String::new());
                }
                let p = places(&self.unit);
                let shown = fixed(to_unit(value, &self.unit), p);
                let unit = report::unit_label(&self.unit);
                let spread = to_unit_difference(sigma, &self.unit);
                let rest = if sigma.is_nan() {
                    unit.to_string()
                } else if spread.is_finite() {
                    // An uncertainty too small for the value's decimals gets one more.
                    let q = if spread > 0.0 && fixed(spread, p).trim_matches(['0', '.']).is_empty()
                    {
                        p + 1
                    } else {
                        p
                    };
                    format!("{unit}  ±{}", fixed(spread, q))
                } else {
                    format!("{unit}  not determined")
                };
                (shown, rest)
            }
        }
    }
}

/// The value of an answer in a unit, or None if it never happens.
pub fn value_in(answer: Answer, unit: &str) -> Option<(f64, f64)> {
    match answer {
        Answer::Never => None,
        Answer::Value { value, sigma } => {
            Some((to_unit(value, unit), to_unit_difference(sigma, unit)))
        }
    }
}
