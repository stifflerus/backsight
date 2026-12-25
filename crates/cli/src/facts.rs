// SPDX-License-Identifier: GPL-3.0-or-later
//! Fact lines in: `.facts` files and `--fact`.
//!
//! A line is one of:
//!
//! - a fact, `[SHOT:] SUBJECT = VALUE [+- SIGMA]`, where the subject is a key
//!   (`load.bc`) or a measure at a place (`height at 100yd`). With `:=` in
//!   place of `=`, it replaces what was said about the subject before;
//! - a question, `? [SHOT:] SUBJECT`, as `--ask` takes it;
//! - a shot, `shot NAME changes KEY...`;
//! - `drop SUBJECT`, which removes what was said about the subject, so
//!   that an input becomes unknown.
//!
//! Text after `#` is a comment, and blank lines are skipped. A fact whose
//! value is `free` or `none` says nothing, so the output of a command reads
//! back in as facts.
use crate::input::{self, Entry, Key, ObservationIn, ShotIn, Source, Spec};

/// One line, read.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Fact {
        shot: Option<String>,
        subject: String,
        value: String,
        replace: bool,
    },
    Ask(String),
    Shot(String),
    Drop(String),
    Nothing,
}

/// Reads one line.
pub fn parse(text: &str) -> Result<Line, String> {
    let line = text.split_once('#').map_or(text, |(l, _)| l).trim();
    if line.is_empty() {
        return Ok(Line::Nothing);
    }
    if let Some(ask) = line.strip_prefix('?') {
        return Ok(Line::Ask(ask.trim().to_string()));
    }
    let word = |w: &str| {
        line.split_once(char::is_whitespace)
            .filter(|(first, _)| first.eq_ignore_ascii_case(w))
            .map(|(_, rest)| rest.trim().to_string())
    };
    if !line.contains('=') {
        if let Some(rest) = word("shot") {
            return Ok(Line::Shot(rest));
        }
        if let Some(rest) = word("drop") {
            return Ok(Line::Drop(rest));
        }
        return Err(format!(
            "\"{line}\": write a fact as SUBJECT = VALUE, like \"load.bc = 0.315\" or \
             \"height at 100yd = 0in\""
        ));
    }
    let (subject, value, replace) = match line.split_once(":=") {
        Some((s, v)) => (s, v, true),
        // A subject may hold a condition, `energy=1000ft-lb`; a value
        // never holds an `=`.
        None => {
            let (s, v) = line.rsplit_once('=').expect("has =");
            (s, v, false)
        }
    };
    let (shot, subject) = input::split_shot(subject.trim());
    let value = value.trim();
    if subject.is_empty() || value.is_empty() {
        return Err(format!(
            "\"{line}\": write a fact as SUBJECT = VALUE, like \"load.bc = 0.315\""
        ));
    }
    Ok(Line::Fact {
        shot: shot.map(str::to_string),
        subject: subject.to_string(),
        value: value.to_string(),
        replace,
    })
}

/// Whether a line's value says nothing: an answer that was not found.
fn says_nothing(value: &str) -> bool {
    let v = value.trim();
    v.eq_ignore_ascii_case("free") || v.eq_ignore_ascii_case("none")
}

/// Adds what a line says to `spec`. Questions are kept in `spec.asks`, and
/// shots named before they are declared are matched up by
/// [`input::name_shots`] once every line is in.
pub fn apply(spec: &mut Spec, text: &str, source: Source) -> Result<(), String> {
    let at = |e: String| format!("{source}: {e}");
    match parse(text).map_err(at)? {
        Line::Nothing => Ok(()),
        Line::Ask(ask) => {
            spec.asks.push((ask, source));
            Ok(())
        }
        Line::Shot(rest) => {
            let shot = ShotIn::parse(&rest, source.clone()).map_err(at)?;
            if spec.shots.iter().any(|s| s.name == shot.name) {
                return Err(at(format!("there are two shots named {}", shot.name)));
            }
            spec.shots.push(shot);
            Ok(())
        }
        Line::Drop(subject) => drop(spec, &subject, &source),
        Line::Fact {
            shot,
            subject,
            value,
            replace,
        } => {
            if says_nothing(&value) {
                return Ok(());
            }
            if let Some(key) = Key::from_path(&subject) {
                if shot.is_some() {
                    return Err(at(format!(
                        "{subject}: a fact about an input is about the first shot; a \
                         shot's own inputs are found from facts about where it went"
                    )));
                }
                let parsed =
                    input::parse_value(key, &value).map_err(|e| at(format!("{subject}: {e}")))?;
                let entry = Entry {
                    key,
                    text: value,
                    value: parsed,
                    source,
                };
                if replace {
                    input::replace(spec, entry)
                } else {
                    input::add(spec, entry)
                }
            } else {
                // Not a measure at a place, so meant as a key.
                let (measure, place) = input::split_at_word(&subject)
                    .ok_or_else(|| at(input::unknown_key(&subject)))?;
                let written = text.split_once('#').map_or(text, |(l, _)| l).trim();
                let mut o: ObservationIn =
                    input::observation(measure.trim(), &value, place, written, source)?;
                o.shot_name = shot.unwrap_or_default();
                if replace {
                    spec.observations.retain(|old| !same_subject(old, &o));
                }
                spec.observations.push(o);
                Ok(())
            }
        }
    }
}

fn same_subject(a: &ObservationIn, b: &ObservationIn) -> bool {
    a.observed == b.observed && a.at == b.at && a.shot_name == b.shot_name
}

/// Removes what was said about a subject: a key, `wind` or `weather`, or a
/// measure at a place.
fn drop(spec: &mut Spec, text: &str, source: &Source) -> Result<(), String> {
    let (shot, subject) = input::split_shot(text.trim());
    if Key::from_path(subject).is_some() || matches!(subject, "wind" | "weather") {
        if shot.is_some() {
            return Err(format!(
                "{source}: drop {text}: inputs are dropped from every shot"
            ));
        }
        return input::drop_keys(spec, subject);
    }
    let usage = || {
        format!(
            "{source}: drop {text}: name a key, wind, weather or a measure at a place, like \
             \"drop height at 100yd\""
        )
    };
    // Not a measure at a place, so meant as a key.
    let (measure, place) = input::split_at_word(subject)
        .ok_or_else(|| format!("{source}: drop {text}: {}", input::unknown_key(subject)))?;
    // Any value will do: only the subject is compared.
    let observed = input::Observed::from_name(measure.trim()).ok_or_else(usage)?;
    let at = input::At::parse(place).map_err(|e| format!("{source}: drop {text}: {e}"))?;
    let shot = shot.unwrap_or_default();
    let before = spec.observations.len();
    spec.observations
        .retain(|o| !(o.observed == observed && o.at == at && o.shot_name == shot));
    if spec.observations.len() == before {
        spec.notes.push(format!(
            "{} was not given, so there is nothing to drop",
            text.trim()
        ));
    } else {
        spec.notes.push(format!("dropped {}", text.trim()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_read() {
        assert_eq!(parse("  # a comment").unwrap(), Line::Nothing);
        assert_eq!(
            parse("load.bc = 0.315 +- 0.01 # published").unwrap(),
            Line::Fact {
                shot: None,
                subject: "load.bc".into(),
                value: "0.315 +- 0.01".into(),
                replace: false
            }
        );
        assert_eq!(
            parse("moved: height at 200yd := 0in").unwrap(),
            Line::Fact {
                shot: Some("moved".into()),
                subject: "height at 200yd".into(),
                value: "0in".into(),
                replace: true
            }
        );
        assert_eq!(
            parse("? distance at far zero").unwrap(),
            Line::Ask("distance at far zero".into())
        );
        assert_eq!(
            parse("shot moved changes rifle.elevation").unwrap(),
            Line::Shot("moved changes rifle.elevation".into())
        );
        assert_eq!(parse("drop load.bc").unwrap(), Line::Drop("load.bc".into()));
        assert!(
            parse("load.bc 0.3")
                .unwrap_err()
                .contains("SUBJECT = VALUE")
        );
        assert!(parse("load.bc =").is_err());
    }

    fn spec(lines: &[&str]) -> Result<Spec, String> {
        let mut spec = Spec::default();
        for (i, l) in lines.iter().enumerate() {
            apply(
                &mut spec,
                l,
                Source::File {
                    path: "t.facts".into(),
                    line: i + 1,
                },
            )?;
        }
        Ok(spec)
    }

    #[test]
    fn facts_are_inputs_or_observations() {
        let s = spec(&[
            "load.drag = G7",
            "load.velocity = 2710fps +- 15",
            "height at 100yd = 0in",
            "weather.temperature = free",
            "time at 2000yd = none # not reached",
        ])
        .unwrap();
        assert_eq!(s.given.len(), 2);
        assert_eq!(s.observations.len(), 1);
        assert_eq!(s.observations[0].text, "height at 100yd = 0in");
        assert_eq!(
            s.observations[0].source,
            Source::File {
                path: "t.facts".into(),
                line: 3
            }
        );
        // Two facts about an input both count; two about the model clash.
        let s = spec(&["load.bc = 0.3", "load.bc = 0.31"]).unwrap();
        assert_eq!((s.given.len(), s.more.len()), (1, 1));
        let e = spec(&["load.drag = G7", "load.drag = G1"]).unwrap_err();
        assert!(e.contains("given twice"), "{e}");
        let s = spec(&["load.bc = 0.3", "load.bc = 0.31", "load.bc := 0.32"]).unwrap();
        assert!(s.more.is_empty());
        let s = spec(&["load.bc = 0.3", "load.bc = 0.31", "drop load.bc"]).unwrap();
        assert!(s.given.is_empty() && s.more.is_empty());
        let s = spec(&["load.bc = 0.3", "load.bc := 0.31"]).unwrap();
        assert_eq!(s.given[&Key::Bc].text, "0.31");
        let s = spec(&["height at 100yd = 0in", "height at 100yd := 1in"]).unwrap();
        assert_eq!(s.observations.len(), 1);
        let e = spec(&["load.bc = 0.3x"]).unwrap_err();
        assert!(e.starts_with("t.facts:1: load.bc: "), "{e}");
        let e = spec(&["speed at 100yd = 3fps"]).unwrap_err();
        assert!(e.contains("unknown measure"), "{e}");
        let e = spec(&["moved: load.bc = 0.3"]).unwrap_err();
        assert!(e.contains("first shot"), "{e}");
    }

    #[test]
    fn drop_removes_what_was_said() {
        let s = spec(&[
            "load.bc = 0.3",
            "height at 100yd = 0in",
            "right at 100yd = 0in",
            "drop load.bc",
            "drop height at 100 yd",
        ])
        .unwrap();
        assert!(s.given.is_empty());
        assert_eq!(s.observations.len(), 1);
        let s = spec(&["drop velocity at 1yd"]).unwrap();
        assert!(s.notes[0].contains("nothing to drop"), "{:?}", s.notes);
        let e = spec(&["drop nonsense"]).unwrap_err();
        assert!(e.contains("unknown key nonsense"), "{e}");
    }
}
