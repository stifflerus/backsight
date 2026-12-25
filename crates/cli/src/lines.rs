// SPDX-License-Identifier: GPL-3.0-or-later
//! Fact lines: what every command prints.
//!
//! One line is one fact: `SUBJECT = VALUE [+- SIGMA]`, with the unit written
//! against the value, as a fact is written in input. An answer that does
//! not exist is `none`, and an unknown the facts leave free is `free`. Text
//! after `#` is a comment, and a line that starts with `#` is all comment:
//! counts, correlations and the like, which a program reading the facts
//! skips. Notes that are not facts go to standard error.
//!
//! Lines come out with single spaces, for programs. On a terminal, [`pad`]
//! lines up the `=`, the values and the `+-` in columns. The text is the
//! same either way, but for the spaces.
use std::fmt::Write;

/// What a command prints: the lines for standard output, and notes for
/// standard error.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printed {
    pub out: String,
    pub notes: Vec<String>,
}

impl From<String> for Printed {
    fn from(out: String) -> Self {
        Printed {
            out,
            notes: Vec::new(),
        }
    }
}

/// One fact line: `subject = value +- sigma # comment`.
pub fn fact(subject: &str, value: &str, sigma: Option<&str>, comment: &str) -> String {
    let mut out = format!("{subject} = {value}");
    if let Some(s) = sigma {
        let _ = write!(out, " +- {s}");
    }
    if !comment.is_empty() {
        let _ = write!(out, " # {comment}");
    }
    out.push('\n');
    out
}

/// A fact line with a comment after it, in place of any it had.
pub fn with_comment(line: &str, comment: &str) -> String {
    let body = line.split_once(" # ").map_or(line, |(b, _)| b).trim_end();
    format!("{body} # {comment}\n")
}

/// A line that is all comment.
pub fn comment(text: &str) -> String {
    format!("# {text}\n")
}

/// A value against its unit, as input writes it: `2710fps`, `59.0F`. A
/// unit written in words keeps a space: `1.2 mach` is never needed, as a
/// Mach number has no unit.
pub fn with_unit(number: &str, unit: &str) -> String {
    format!("{number}{}", plain_unit(unit))
}

/// A unit as input reads it, in plain ASCII.
pub fn plain_unit(unit: &str) -> &str {
    match unit {
        "f" => "F",
        "c" => "C",
        "k" => "K",
        u => u,
    }
}

/// The subject of a fact line, if it is one.
pub fn subject_of(line: &str) -> Option<&str> {
    (!line.starts_with('#'))
        .then(|| line.split_once(" = "))
        .flatten()
        .map(|(s, _)| s.trim())
}

/// `block` then `more`, without the facts of `block` that `more` states
/// again: a value asked for is printed once, as asked.
pub fn followed_by(block: &str, more: &str) -> String {
    let again: Vec<&str> = more.lines().filter_map(subject_of).collect();
    let mut out: String = block
        .lines()
        .filter(|l| subject_of(l).is_none_or(|s| !again.contains(&s)))
        .flat_map(|l| [l, "\n"])
        .collect();
    out += more;
    out
}

/// Lines up fact lines in columns: the subjects, then the `=`, the values
/// (right-aligned, so that their units line up at the end) and the `+-`.
/// Comment lines, and the comment after a fact, are left as they are.
pub fn pad(text: &str) -> String {
    struct Parts<'a> {
        subject: &'a str,
        value: &'a str,
        sigma: Option<&'a str>,
        comment: Option<&'a str>,
    }
    fn split(line: &str) -> Option<Parts<'_>> {
        if line.starts_with('#') {
            return None;
        }
        let (body, comment) = match line.split_once(" # ") {
            Some((b, c)) => (b, Some(c)),
            None => (line, None),
        };
        let (subject, rest) = body.split_once(" = ")?;
        let (value, sigma) = match rest.split_once(" +- ") {
            Some((v, s)) => (v, Some(s)),
            None => (rest, None),
        };
        Some(Parts {
            subject,
            value,
            sigma,
            comment,
        })
    }
    let parts: Vec<Option<Parts>> = text.lines().map(split).collect();
    let width = |f: &dyn Fn(&Parts) -> usize| parts.iter().flatten().map(f).max().unwrap_or(0);
    let ws = width(&|p| p.subject.chars().count());
    let wv = width(&|p| p.value.chars().count());
    let wg = width(&|p| p.sigma.map_or(0, |s| s.chars().count() + 3));
    let mut out = String::new();
    for (line, p) in text.lines().zip(&parts) {
        let Some(p) = p else {
            let _ = writeln!(out, "{line}");
            continue;
        };
        let mut l = format!("{:ws$} = {:>wv$}", p.subject, p.value);
        let sigma = p.sigma.map_or(String::new(), |s| format!(" +- {s}"));
        if let Some(c) = p.comment {
            let _ = write!(l, "{sigma:wg$}  # {c}");
        } else {
            l.push_str(&sigma);
        }
        let _ = writeln!(out, "{}", l.trim_end());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fact_is_one_line() {
        assert_eq!(
            fact("load.bc", "0.315lb/in2", Some("0.016"), ""),
            "load.bc = 0.315lb/in2 +- 0.016\n"
        );
        assert_eq!(
            fact("distance at subsonic", "none", None, "not reached"),
            "distance at subsonic = none # not reached\n"
        );
        assert_eq!(comment("8 facts"), "# 8 facts\n");
        assert_eq!(with_unit("59.0", "f"), "59.0F");
    }

    #[test]
    fn padding_lines_up_the_columns_and_changes_nothing_else() {
        let text = "# 2 facts\n\
                    load.velocity = 2710fps +- 15\n\
                    load.bc = 0.315lb/in2 +- 0.016\n\
                    shot.look_angle = free # give shot.look_angle\n";
        let padded = pad(text);
        assert_eq!(
            padded,
            "# 2 facts\n\
             load.velocity   =     2710fps +- 15\n\
             load.bc         = 0.315lb/in2 +- 0.016\n\
             shot.look_angle =        free          # give shot.look_angle\n"
        );
        let squeezed: Vec<String> = padded
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let plain: Vec<String> = text
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(squeezed, plain);
    }
}
