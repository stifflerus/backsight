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
    /// The fact lines whose subject, less any shot, starts with `start`.
    fn block(&self, start: &str) -> Vec<&str> {
        let block: Vec<&str> = self
            .out
            .lines()
            .filter(|l| subject(l).is_some_and(|s| s.starts_with(start)))
            .collect();
        assert!(!block.is_empty(), "no answer {start:?} in\n{}", self.out);
        block
    }
    /// The fact line whose subject, less any shot, is `label`. With more
    /// than one, the last: the answer, not the solved value before it.
    fn line(&self, label: &str) -> &str {
        self.out
            .lines()
            .rfind(|l| subject(l) == Some(label))
            .unwrap_or_else(|| panic!("no fact {label:?} in\n{}", self.out))
    }
    /// The number of the fact that answers `ask`, which is its comment.
    fn asked(&self, ask: &str) -> f64 {
        let line = self
            .out
            .lines()
            .find(|l| l.ends_with(&format!(" # {ask}")))
            .unwrap_or_else(|| panic!("no answer to {ask:?} in\n{}", self.out));
        first_number(value(line))
    }
    /// The number of the fact `label`.
    fn number(&self, label: &str) -> f64 {
        first_number(value(self.line(label)))
    }
}

/// A fact line's subject, less any shot.
fn subject(line: &str) -> Option<&str> {
    if line.starts_with('#') {
        return None;
    }
    let (s, _) = line.split_once(" = ")?;
    Some(s.split_once(": ").map_or(s, |(_, s)| s).trim())
}

/// A fact line's value, such as `75yd`.
fn value(line: &str) -> &str {
    let rest = line.split_once(" = ").map_or("", |(_, r)| r);
    rest.split_whitespace().next().unwrap_or("")
}

/// The σ of a fact line.
fn sigma(line: &str) -> f64 {
    let rest = line.split_once(" +- ").expect(line).1;
    first_number(rest.split_whitespace().next().unwrap())
}

/// The leading number of a value such as `2.3moa`.
fn first_number(text: &str) -> f64 {
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || "+-.e".contains(c)))
        .unwrap_or(text.len());
    text[..end]
        .parse()
        .unwrap_or_else(|_| panic!("no number in {text:?}"))
}

/// The numbers of a block's solutions, in order.
fn solutions(block: &[&str]) -> Vec<f64> {
    block
        .iter()
        .map(|l| value(l))
        .filter(|v| *v != "none")
        .map(first_number)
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
    let height = format!("height at {at} = 0in");
    let right = format!("right at {at} = 0in");
    let mut args = vec!["solve", "tikka.facts", "eldm-140.facts", "@std"];
    args.extend(["--fact", &height, "--fact", &right]);
    args.extend_from_slice(rest);
    run(&args)
}

/// `solve` on the sample rifle and load in standard air, with `rest`.
fn std_solve(rest: &[&str]) -> Run {
    let mut args = vec![
        "solve",
        "tikka.facts",
        "eldm-140.facts",
        "zero-100yd.facts",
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
    let zeros = r.block("distance at height=0in ");
    assert_eq!(zeros.len(), 2, "{}", r.out);
    assert!(zeros[0].starts_with("distance at height=0in rising = "));
    assert!(zeros[1].starts_with("distance at height=0in falling = "));
    let zeros = solutions(&zeros);
    close(zeros[0], r.number("distance at near zero"), 0.0);
    close(zeros[1], r.number("distance at far zero"), 0.0);
    let deep = solutions(&r.block("distance at height=-20in falling"));
    close(deep[0], r.number("distance at falling to -20in"), 0.0);
    let mach = solutions(&r.block("distance at mach=1.2 falling"));
    close(mach[0], r.number("distance at mach 1.2"), 0.0);
    let energy = solutions(&r.block("distance at energy=1000ft-lb falling"));
    close(energy[0], r.number("distance at energy=1000ft-lb"), 0.0);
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
    // Each answer is one line per solution, so the filtered asks repeat
    // the lines of the one that is not.
    let lines = r.block("distance at height=1in ");
    assert_eq!(lines.len(), 4, "{}", r.out);
    assert_eq!((lines[0], lines[1]), (lines[3], lines[2]));
    let both = solutions(&lines[..2]);
    assert!(both[0] < both[1]);
    let never = r.line("distance at height=10in");
    assert!(
        never.contains(" = none # the height ran from -1.9 in"),
        "{never}"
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
    let energy = r.line("distance at energy=5000ft-lb");
    assert!(
        energy.contains(" = none # the energy ran from 2283 ft-lb to"),
        "{energy}"
    );
    assert!(energy.ends_with("in 30 s of flight (settings.max_time)"));
    let calm = r.line("distance at windage=1mil");
    assert!(calm.contains("stayed at 0.00 mil"), "{calm}");
    let filtered = r.line("distance at height=-20in rising");
    assert!(filtered.contains("never rising"), "{filtered}");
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
    assert_eq!(solutions(&r.block("height at velocity=1002fps")).len(), 1);
    let t = solutions(&r.block("time at energy=1500ft-lb"))[0];
    assert!((0.3..0.6).contains(&t), "{t}");
    // E = m v² / 2 with 140 gr: 1000 ft-lb is 1793 fps.
    let v = solutions(&r.block("velocity at energy=1000ft-lb"))[0];
    close(v, 1793.5, 1.0);
    let out_of_elevation = solutions(&r.block("distance at elevation=30mil rising"))[0];
    assert!(out_of_elevation > 1500.0, "{out_of_elevation}");
    // A Mach number has an uncertainty too.
    assert_eq!(r.line("mach at 1000yd"), "mach at 1000yd = 1.30 +- 0.05");
}

#[test]
fn questions_that_cannot_be_evaluated_are_errors() {
    run(&[
        "solve",
        "tikka.facts",
        "@std",
        "--fact",
        "load.drag := G7",
        "--fact",
        "load.bc := 0.3",
        "--fact",
        "load.velocity := 2700fps",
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
    // Pushed 2 in right, it comes from the left: a negative from_right.
    let found = asked.asked("wind.from_right mph where right=2in at 1000yd");
    assert!(found < 0.0, "{}", asked.out);
    let by_hand = std_solve(&[
        "--drop",
        "wind.from_right",
        "--fact",
        "right at 1000yd = 2in+-0.001in",
    ])
    .ok();
    close(found, by_hand.number("wind.from_right"), 0.05);
}

#[test]
fn an_inverse_question_for_elevation_moves_the_zero() {
    let asked = std_solve(&["--ask", "rifle.elevation mil where height=0in at 250yd"]).ok();
    let moved = zeroed_solve("250yd", &["--angle", "mil"]).ok();
    let found = asked.asked("rifle.elevation mil where height=0in at 250yd");
    close(found, moved.number("rifle.elevation"), 0.01);
}

#[test]
fn an_inverse_question_finds_the_low_launch_angle() {
    // One search from the current aim finds the low arc; the high one needs
    // searches from other starting points (issue 45).
    let r = std_solve(&[
        "--fact",
        "settings.max_time := 300s",
        "--fact",
        "load.bc := 0.315+-0",
        "--ask",
        "rifle.elevation deg where height=0in at 600yd",
    ])
    .ok();
    let angle = r.asked("rifle.elevation deg where height=0in at 600yd");
    assert!(angle > 0.0 && angle < 1.0, "{}", r.out);
}

#[test]
fn inverse_questions_agree_with_the_recipes() {
    // fit bc, with the observation made exact.
    let asked = std_solve(&["--ask", "load.bc where distance=1290yd at subsonic"]).ok();
    let fitted = run(&[
        "fit",
        "bc",
        "tikka.facts",
        "eldm-140.facts",
        "zero-100yd.facts",
        "@std",
        "--fact",
        "distance at subsonic = 1290yd+-0.1yd",
    ])
    .ok();
    let bc = asked.asked("load.bc where distance=1290yd at subsonic");
    close(bc, fitted.number("load.bc"), 0.001);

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
    let a = r.asked("load.velocity fps where distance=1000yd at transonic");
    let b = r.asked("load.velocity fps where mach=1.2 at 1000yd");
    close(a, b, 2.0);
    assert!(r.asked("load.velocity fps where energy=1500ft-lb at 500yd") > 2710.0);
}

#[test]
fn an_inverse_question_reports_wide_and_unmet_answers() {
    let r = std_solve(&[
        "--fact",
        "wind.from_right := 5mph",
        "--ask",
        "load.velocity fps where right=-20in at 1000yd",
        "--ask",
        "weather.temperature F where velocity=1700fps at 800yd",
    ])
    .ok();
    let ask = "load.velocity fps where right=-20in at 1000yd";
    assert!(r.asked(ask) > 0.0);
    let wide = r.out.lines().find(|l| l.ends_with(ask)).unwrap();
    assert!(sigma(wide) > 100.0, "{wide}");
    let warm = "weather.temperature F where velocity=1700fps at 800yd";
    let warm = r.out.lines().find(|l| l.ends_with(warm)).unwrap();
    assert!(
        warm.starts_with("ask2: weather.temperature = ") && warm.contains("F +- "),
        "{warm}"
    );
    // No velocity puts the bullet 2 in right against this wind: the
    // condition is a fact that cannot be met.
    std_solve(&[
        "--fact",
        "wind.from_right := 5mph",
        "--ask",
        "load.velocity fps where right=2in at 1000yd",
    ])
    .fails_with("unmet: \"load.velocity fps where right=2in at 1000yd\" (--ask)");
}
