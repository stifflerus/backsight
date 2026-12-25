// SPDX-License-Identifier: GPL-3.0-or-later
//! Questions with sets of solutions: `MEASURE where CONDITION` and
//! `KEY where CONDITION at WHERE`. Where the general path can be compared
//! with an existing command or point, it must agree.
use std::path::PathBuf;
use std::process::Command;

struct Run {
    ok: bool,
    out: String,
    err: String,
}

impl Run {
    fn ok(self) -> Self {
        assert!(self.ok, "failed:\n{}{}", self.out, self.err);
        self
    }
    fn fails_with(self, text: &str) -> Self {
        assert!(!self.ok, "succeeded, expected {text:?}:\n{}", self.out);
        assert!(
            self.err.contains(text),
            "expected {text:?} in:\n{}",
            self.err
        );
        self
    }
    /// The lines of the answer to the question described as `heading`: its
    /// heading, then the solutions and notes under it.
    fn block(&self, heading: &str) -> Vec<&str> {
        let mut lines = self.out.lines().map(str::trim);
        let first = lines
            .position(|l| l.starts_with(heading))
            .unwrap_or_else(|| panic!("no answer {heading:?} in\n{}", self.out));
        let all: Vec<&str> = self.out.lines().collect();
        let indent = |l: &str| l.len() - l.trim_start().len();
        let base = indent(all[first]);
        let mut block = vec![all[first].trim()];
        for l in &all[first + 1..] {
            if indent(l) <= base {
                break;
            }
            block.push(l.trim());
        }
        block
    }
    /// The line of output that starts with `label`, trimmed.
    fn line(&self, label: &str) -> &str {
        self.out
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with(label))
            .unwrap_or_else(|| panic!("no line starting {label:?} in\n{}", self.out))
    }
    /// The first number on the line of output that starts with `label`.
    fn number(&self, label: &str) -> f64 {
        let line = self
            .out
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with(label))
            .unwrap_or_else(|| panic!("no line starting {label:?} in\n{}", self.out));
        first_number(&line[label.len()..])
    }
}

fn first_number(text: &str) -> f64 {
    text.split_whitespace()
        .find_map(|w| w.parse().ok())
        .unwrap_or_else(|| panic!("no number in {text:?}"))
}

/// The numbers of a block's solution lines, in order.
fn solutions(block: &[&str]) -> Vec<f64> {
    block[1..]
        .iter()
        .filter(|l| {
            let w = l.split_whitespace().next().unwrap_or("");
            w.parse::<f64>().is_ok() || ["rising", "falling"].contains(&w) || l.contains(" of ")
        })
        .map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            // Skip a label: "rising", "1 of 2".
            let skip = match words.as_slice() {
                [_, "of", _, ..] => 3,
                [w, ..] if w.parse::<f64>().is_err() => 1,
                _ => 0,
            };
            first_number(&words[skip..].join(" "))
        })
        .collect()
}

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples")
}

fn run(args: &[&str]) -> Run {
    let o = Command::new(env!("CARGO_BIN_EXE_backsight"))
        .args(args)
        .current_dir(samples())
        .output()
        .unwrap();
    Run {
        ok: o.status.success(),
        out: String::from_utf8(o.stdout).unwrap(),
        err: String::from_utf8(o.stderr).unwrap(),
    }
}

/// `solve` on the sample rifle and load in standard air, zeroed at `at`,
/// with `rest`.
fn zeroed_solve(at: &str, rest: &[&str]) -> Run {
    let height = format!("height 0in at {at}");
    let right = format!("right 0in at {at}");
    let mut args = vec!["solve", "tikka.toml", "eldm-140.toml", "@std"];
    args.extend(["--observe", &height, "--observe", &right]);
    args.extend_from_slice(rest);
    run(&args)
}

/// `solve` on the sample rifle and load in standard air, with `rest`.
fn std_solve(rest: &[&str]) -> Run {
    let mut args = vec![
        "solve",
        "tikka.toml",
        "eldm-140.toml",
        "zero-100yd.toml",
        "@std",
    ];
    args.extend_from_slice(rest);
    run(&args)
}

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} vs {b}");
}

#[test]
fn a_crossing_agrees_with_the_named_points() {
    let r = std_solve(&[
        "--ask",
        "distance yd where height=0in",
        "--ask",
        "distance yd at near zero",
        "--ask",
        "distance yd at far zero",
        "--ask",
        "distance yd where height=-20in",
        "--ask",
        "distance yd at falling to -20in",
        "--ask",
        "distance yd where mach=1.2",
        "--ask",
        "distance yd at transonic",
        "--ask",
        "distance yd where energy=1000ft-lb",
        "--ask",
        "distance yd at energy 1000ft-lb",
    ])
    .ok();
    let zeros = r.block("distance where height = 0 in: 2 solutions");
    assert!(zeros[1].starts_with("rising") && zeros[2].starts_with("falling"));
    let zeros = solutions(&zeros);
    close(zeros[0], r.number("distance at the near zero"), 0.0);
    close(zeros[1], r.number("distance at the far zero"), 0.0);
    let deep = solutions(&r.block("distance where height = -20 in: 1 solution"));
    close(deep[0], r.number("distance at falling to -20 in"), 0.0);
    let mach = solutions(&r.block("distance where mach = 1.2: 1 solution"));
    close(mach[0], r.number("distance at mach 1.2"), 0.0);
    let energy = solutions(&r.block("distance where energy = 1000 ft-lb: 1 solution"));
    close(energy[0], r.number("distance at energy 1000 ft-lb"), 0.0);
    // The hand conversion the issue describes: 1000 ft-lb is mach 1.606 here.
    close(energy[0], 694.0, 2.0);
}

#[test]
fn every_crossing_is_reported_and_filters_pick_one() {
    // A 200 yd zero rises a little over 1 in above the line of sight.
    let r = zeroed_solve(
        "200yd",
        &[
            "--ask",
            "distance yd where height=1in",
            "--ask",
            "distance yd where height=1in falling",
            "--ask",
            "distance yd where height=1in rising",
            "--ask",
            "distance yd where height=10in",
        ],
    )
    .ok();
    let both = solutions(&r.block("distance where height = 1 in: 2 solutions"));
    let falling = solutions(&r.block("distance where height = 1 in, falling: 1 solution"));
    let rising = solutions(&r.block("distance where height = 1 in, rising: 1 solution"));
    assert!(both[0] < both[1]);
    assert_eq!((rising[0], falling[0]), (both[0], both[1]));
    let never = r.block("distance where height = 10 in: no solutions");
    assert!(
        never[1].contains("the height ran from -1.9 in"),
        "{never:?}"
    );
}

#[test]
fn no_solutions_says_what_the_measure_did() {
    let r = std_solve(&[
        "--ask",
        "distance yd where energy=5000ft-lb",
        "--ask",
        "distance yd where windage=1mil",
        "--ask",
        "distance yd where height=-20in rising",
    ])
    .ok();
    let energy = r.block("distance where energy = 5000 ft-lb: no solutions");
    assert!(
        energy[1].starts_with("the energy ran from 2283 ft-lb to"),
        "{energy:?}"
    );
    assert!(energy[1].contains("in 30 s of flight (settings.max_time)"));
    let calm = r.block("distance where windage = 1 mil: no solutions");
    assert!(calm[1].contains("stayed at 0.00 mil"), "{calm:?}");
    let filtered = r.block("distance where height = -20 in, rising: no solutions");
    assert!(filtered[1].contains("never rising"), "{filtered:?}");
}

#[test]
fn other_measures_can_be_asked_where_a_condition_holds() {
    let r = std_solve(&[
        "--ask",
        "height in where velocity=1002fps",
        "--ask",
        "time s where energy=1500ft-lb",
        "--ask",
        "velocity fps where energy=1000ft-lb",
        "--ask",
        "distance yd where elevation=30mil rising",
        "--ask",
        "mach at 1000yd",
    ])
    .ok();
    assert_eq!(
        solutions(&r.block("height where velocity = 1002 fps: 1 solution")).len(),
        1
    );
    let t = solutions(&r.block("time where energy = 1500 ft-lb: 1 solution"))[0];
    assert!((0.3..0.6).contains(&t), "{t}");
    // E = m v² / 2 with 140 gr: 1000 ft-lb is 1793 fps.
    let v = solutions(&r.block("velocity where energy = 1000 ft-lb: 1 solution"))[0];
    close(v, 1793.5, 1.0);
    let out_of_elevation = solutions(&r.block("distance where elevation = 30 mil, rising"))[0];
    assert!(out_of_elevation > 1500.0, "{out_of_elevation}");
    // A Mach number now has an uncertainty.
    // Its ± sits in the uncertainty column, as other answers' do.
    let mach = r
        .out
        .lines()
        .find(|l| l.contains("mach at 1000 yd"))
        .unwrap();
    assert!(
        mach.contains("1.30") && mach.ends_with("±0.05"),
        "{}",
        r.out
    );
}

#[test]
fn questions_that_cannot_be_evaluated_are_errors() {
    run(&[
        "solve",
        "tikka.toml",
        "@std",
        "--set",
        "load.drag=G7",
        "--set",
        "load.bc=0.3",
        "--set",
        "load.velocity=2700fps",
        "--ask",
        "distance yd where energy=1000ft-lb",
    ])
    .fails_with("depends on mass\nhint: mass: give load.mass");
    std_solve(&["--ask", "distance yd where speed=1000fps"]).fails_with("is not a condition");
    std_solve(&["--ask", "distance yd where energy"]).fails_with("give the value");
    std_solve(&["--ask", "distance yd where energy=1000"]).fails_with("no unit");
    std_solve(&["--ask", "distance yd where height=1in at 600yd"]).fails_with("needs no \"at\"");
    std_solve(&["--ask", "wind.from_right mph where right=2in"]).fails_with("say where");
    std_solve(&["--ask", "wind.from_right mph at 1000yd"]).fails_with("is an input");
    std_solve(&["--ask", "load.mass gr where energy=1000ft-lb at 500yd"])
        .fails_with("not something the solver can find");
    std_solve(&["--ask", "load.nothing where energy=1000ft-lb at 500yd"]).fails_with("unknown key");
    std_solve(&["--ask", "wind.speed mph where right=2in at 1000yd"])
        .fails_with("ask for wind.from_right");
    std_solve(&[
        "--ask",
        "load.velocity fps where distance=700yd at distance 600yd",
    ])
    .fails_with("says nothing");
}

#[test]
fn an_inverse_question_matches_free_and_observe() {
    let asked = std_solve(&["--ask", "wind.from_right mph where right=2in at 1000yd"]).ok();
    let heading = "wind.from_right where right = 2 in at 1000 yd";
    assert!(
        asked.line(heading).contains("from the left"),
        "{}",
        asked.out
    );
    let by_hand = std_solve(&[
        "--free",
        "wind.from_right",
        "--observe",
        "right 2in+-0.001in at 1000yd",
    ])
    .ok();
    close(asked.number(heading), by_hand.number("crosswind"), 0.05);
}

#[test]
fn an_inverse_question_for_elevation_moves_the_zero() {
    let asked = std_solve(&["--ask", "rifle.elevation mil where height=0in at 250yd"]).ok();
    let moved = zeroed_solve("250yd", &["--angle", "mil"]).ok();
    let found = asked.number("rifle.elevation where height = 0 in at 250 yd");
    close(found, moved.number("elevation"), 0.01);
}

#[test]
fn an_inverse_question_finds_the_low_launch_angle() {
    // One search from the current aim finds the low arc; the high one needs
    // searches from other starting points (issue 45).
    let r = std_solve(&[
        "--set",
        "settings.max_time=300s",
        "--set",
        "load.bc=0.315+-0",
        "--ask",
        "rifle.elevation deg where height=0in at 600yd",
    ])
    .ok();
    let angle = r.number("rifle.elevation where height = 0 in at 600 yd");
    assert!(angle > 0.0 && angle < 1.0, "{}", r.out);
}

#[test]
fn inverse_questions_agree_with_the_recipes() {
    // fit bc, with the observation made exact.
    let asked = std_solve(&["--ask", "load.bc where distance=1290yd at subsonic"]).ok();
    let fitted = run(&[
        "fit",
        "bc",
        "tikka.toml",
        "eldm-140.toml",
        "zero-100yd.toml",
        "@std",
        "--observe",
        "distance 1290yd+-0.1yd at subsonic",
    ])
    .ok();
    let bc = asked.number("load.bc where distance = 1290 yd at mach 1");
    close(bc, fitted.number("fitted       BC"), 0.001);

    // The muzzle velocity to stay supersonic to 1000 yd, asked two ways.
    let r = std_solve(&[
        "--ask",
        "load.velocity fps where distance=1000yd at transonic",
        "--ask",
        "load.velocity fps where mach=1.2 at 1000yd",
        "--ask",
        "load.velocity fps where energy=1500ft-lb at 500yd",
    ])
    .ok();
    let a = r.number("load.velocity where distance = 1000 yd at mach 1.2");
    let b = r.number("load.velocity where mach = 1.2 at 1000 yd");
    close(a, b, 2.0);
    assert!(r.number("load.velocity where energy = 1500 ft-lb at 500 yd") > 2710.0);
}

#[test]
fn an_inverse_question_reports_wide_and_unmet_answers() {
    let r = std_solve(&[
        "--set",
        "wind.from_right=5mph",
        "--ask",
        "load.velocity fps where right=-20in at 1000yd",
        "--ask",
        "weather.temperature F where velocity=1700fps at 800yd",
    ])
    .ok();
    let wide = r.line("load.velocity where right = -20 in at 1000 yd");
    assert!(wide.contains("±"), "{wide}");
    assert!(r.number("load.velocity where right = -20 in at 1000 yd") > 0.0);
    let warm = r.line("weather.temperature where velocity = 1700 fps at 800 yd");
    assert!(warm.contains("°F"), "{warm}");
    // No velocity puts the bullet 2 in right against this wind: the
    // condition is a fact that cannot be met.
    std_solve(&[
        "--set",
        "wind.from_right=5mph",
        "--ask",
        "load.velocity fps where right=2in at 1000yd",
    ])
    .fails_with("unmet: \"load.velocity fps where right=2in at 1000yd\" (--ask)");
}
