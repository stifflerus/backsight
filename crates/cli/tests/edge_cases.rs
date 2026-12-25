// SPDX-License-Identifier: GPL-3.0-or-later
//! Extreme and malformed input to the `backsight` command: values, ranges,
//! questions, observations, files and option combinations. Physics and
//! solver edge cases are tested in the core crate.
use std::path::{Path, PathBuf};
use std::process::Command;

struct Run {
    ok: bool,
    out: String,
    err: String,
}

impl Run {
    /// Fails unless the command succeeded.
    fn ok(self) -> Self {
        assert!(self.ok, "failed:\n{}{}", self.out, self.err);
        self
    }
    /// Fails unless the command failed with `text` in its error.
    fn fails_with(self, text: &str) -> Self {
        assert!(!self.ok, "succeeded, expected {text:?}:\n{}", self.out);
        assert!(
            self.err.contains(text),
            "expected {text:?} in:\n{}",
            self.err
        );
        self
    }
    /// Fails unless the output has a line starting with `start` (after
    /// spaces) that contains `has`.
    fn line(&self, start: &str, has: &str) -> &Self {
        assert!(
            self.out
                .lines()
                .map(str::trim_start)
                .any(|l| l.starts_with(start) && l.contains(has)),
            "no line starting {start:?} with {has:?} in\n{}",
            self.out
        );
        self
    }
}

const TIKKA: &str = include_str!("../samples/tikka.facts");
const ELDM: &str = include_str!("../samples/eldm-140.facts");
const ZERO: &str = include_str!("../samples/zero-100yd.facts");

/// A fresh directory with the sample rifle and load, plus `files`.
fn dir(test: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("edge-{test}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("tikka.facts"), TIKKA).unwrap();
    std::fs::write(d.join("eldm-140.facts"), ELDM).unwrap();
    std::fs::write(d.join("zero-100yd.facts"), ZERO).unwrap();
    for (name, bytes) in files {
        std::fs::write(d.join(name), bytes).unwrap();
    }
    d
}

fn run_in(d: &Path, args: &[&str]) -> Run {
    let o = Command::new(env!("CARGO_BIN_EXE_backsight"))
        .args(args)
        .current_dir(d)
        .output()
        .unwrap();
    Run {
        ok: o.status.success(),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// Runs `command` (one or more words) on the sample rifle and load, zeroed
/// at 100 yd, with @std, then `rest`.
fn std_run(test: &str, command: &str, rest: &[&str]) -> Run {
    let d = dir(test, &[]);
    let mut args: Vec<&str> = command.split(' ').collect();
    args.extend(["tikka.facts", "eldm-140.facts", "zero-100yd.facts", "@std"]);
    args.extend_from_slice(rest);
    run_in(&d, &args)
}

/// The same, with no zero: only `rest` says where the bullet went.
fn bare_run(test: &str, command: &str, rest: &[&str]) -> Run {
    let d = dir(test, &[]);
    let mut args: Vec<&str> = command.split(' ').collect();
    args.extend(["tikka.facts", "eldm-140.facts", "@std"]);
    args.extend_from_slice(rest);
    run_in(&d, &args)
}

/// The same, zeroed at `at` instead.
fn zeroed_run(test: &str, command: &str, at: &str, rest: &[&str]) -> Run {
    let d = dir(test, &[]);
    let height = format!("height at {at} = 0in");
    let right = format!("right at {at} = 0in");
    let mut args: Vec<&str> = command.split(' ').collect();
    args.extend(["tikka.facts", "eldm-140.facts", "@std"]);
    args.extend(["--fact", &height, "--fact", &right]);
    args.extend_from_slice(rest);
    run_in(&d, &args)
}

/// The fact lines of an output: subject (without any shot), value, σ and
/// comment.
fn facts(out: &str) -> Vec<(&str, &str, Option<&str>, &str)> {
    out.lines()
        .filter_map(|l| {
            let (subject, rest) = l.split_once(" = ")?;
            let subject = subject.trim();
            let subject = subject.split_once(": ").map_or(subject, |(_, s)| s);
            let (rest, comment) = rest.split_once(" # ").unwrap_or((rest, ""));
            let (value, sigma) = match rest.split_once(" +- ") {
                Some((v, s)) => (v.trim(), Some(s.trim())),
                None => (rest.trim(), None),
            };
            Some((subject, value, sigma, comment))
        })
        .collect()
}

/// The leading number of a value such as `2.3moa`.
fn number(value: &str) -> f64 {
    let end = value
        .find(|c: char| !(c.is_ascii_digit() || "+-.e".contains(c)))
        .unwrap_or(value.len());
    value[..end]
        .parse()
        .unwrap_or_else(|_| panic!("no number in {value:?}"))
}

/// The value of the fact whose subject is `label`, or whose comment holds it.
fn answer(r: &Run, label: &str) -> f64 {
    let (_, value, _, _) = facts(&r.out)
        .into_iter()
        .find(|(s, _, _, c)| *s == label || c.contains(label))
        .unwrap_or_else(|| panic!("no {label:?} in\n{}", r.out));
    number(value)
}

/// The σ of the fact whose subject is `label`.
fn sigma(r: &Run, label: &str) -> String {
    let (_, _, sigma, _) = facts(&r.out)
        .into_iter()
        .find(|(s, _, _, _)| *s == label)
        .unwrap_or_else(|| panic!("no {label:?} in\n{}", r.out));
    sigma
        .unwrap_or_else(|| panic!("{label} is exact in\n{}", r.out))
        .to_owned()
}

/// The distances of a table's rows, as written.
fn distances(r: &Run) -> Vec<&str> {
    facts(&r.out)
        .into_iter()
        .filter_map(|(s, _, _, _)| s.strip_prefix("time at "))
        .collect()
}

// ---- values ----

#[test]
fn values_that_are_not_finite_numbers_are_refused() {
    for (value, error) in [
        ("NaNfps", "does not start with a number"),
        ("inffps", "does not start with a number"),
        ("1e309fps", "is not a finite number"),
        ("", "write a fact as SUBJECT = VALUE"),
        ("fps", "does not start with a number"),
        ("2710,5fps", "unknown unit"),
        ("0x10fps", "unknown unit"),
    ] {
        std_run(
            "finite",
            "check",
            &["--fact", &format!("load.velocity := {value}")],
        )
        .fails_with(error);
    }
}

#[test]
fn uncertainties_must_be_positive_and_of_the_same_kind() {
    for (value, error) in [
        ("2710fps+--5", "cannot be negative"),
        ("2710fps+-5yd", "yd is a length, but a speed is needed"),
        ("2710fps+-10+-5", "unknown unit"),
    ] {
        std_run(
            "sigma",
            "check",
            &["--fact", &format!("load.velocity := {value}")],
        )
        .fails_with(error);
    }
}

#[test]
fn number_forms_that_are_accepted() {
    for value in [
        "2710fps±5",
        "2710FPS",
        "2710.fps",
        "2.71e3fps",
        "2710 fps",
        "2710 fps +- 5 fps",
    ] {
        std_run(
            "forms",
            "check",
            &["--fact", &format!("load.velocity := {value}")],
        )
        .ok()
        .line("Free", "0");
    }
    std_run("forms", "check", &["--fact", "load.bc := .3"]).ok();
    std_run("forms", "check", &["--fact", "load.bc := 0.3+-200%"]).ok();
}

#[test]
fn a_clock_direction_has_hours_from_0_to_12() {
    for hour in ["13", "-1"] {
        std_run(
            "clock",
            "check",
            &[
                "--fact",
                "wind.speed := 5mph",
                "--fact",
                &format!("wind.from := {hour} o'clock"),
            ],
        )
        .fails_with("the hour must be from 0 to 12");
    }
}

#[test]
fn physically_impossible_values_are_refused() {
    for set in [
        "load.velocity=0fps",
        "load.velocity=-2710fps",
        "load.velocity=20000fps",
        "load.bc=0",
        "load.bc=-0.3",
        "weather.temperature=-300C",
        "weather.temperature=0K",
        "weather.humidity=150%",
        "weather.humidity=-10%",
        "weather.station_pressure=0Pa",
        "settings.step=0m",
        "settings.max_time=0s",
        "shot.look_angle=400deg",
        "rifle.sight_height=10ft",
    ] {
        let r = std_run(
            "impossible",
            "solve",
            &["--fact", &set.replacen('=', " := ", 1)],
        );
        assert!(!r.ok, "{set} was accepted:\n{}", r.out);
    }
}

#[test]
fn refusals_name_the_key_and_what_is_allowed() {
    for (set, says) in [
        (
            "load.velocity=20000fps",
            "load.velocity = \"20000fps\" (--fact) is out of range",
        ),
        ("settings.step=1mm", "settings.step = \"1mm\" (--fact)"),
        ("wind.from_right=300mph", "from -223.69 mph to 223.69 mph"),
        ("shot.look_angle=400deg", "from -90 deg to 90 deg"),
        ("rifle.sight_height=10ft", "from -3.2808 ft to 3.2808 ft"),
        ("weather.altitude=30km", "from -1 km to 11 km"),
        ("settings.max_time=1000000s", "at most 300 s"),
    ] {
        let r = std_run(
            "refusals",
            "check",
            &["--fact", &set.replacen('=', " := ", 1)],
        )
        .fails_with(says);
        assert!(!r.err.contains("invalid input"), "{}", r.err);
    }
    std_run("refusals", "solve", &["--fact", "elevation at 0yd = 1mil"])
        .fails_with("elevation at 0 yd (--fact): an angle is not defined at the muzzle");
    let mut many = Vec::new();
    for i in 1..=25 {
        many.push("--fact".to_string());
        many.push(format!("velocity at {}yd = 2600fps", i * 10));
    }
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    std_run("refusals", "solve", &many).fails_with("27 observations, more than the limit of 24");
    // The option typed is quoted, not the question built from it.
    let r = std_run("refusals", "dope", &["--at", "650yd+-5yd"]).fails_with("--at \"650yd+-5yd\"");
    assert!(!r.err.contains("--ask"), "{}", r.err);
}

// ---- table ranges ----

#[test]
fn a_table_past_reach_keeps_the_rows_reached() {
    let range = ["--range", "0..8000yd", "--step", "2000yd"];
    let r = std_run("table-reach", "table", &range).ok();
    assert_eq!(distances(&r), ["0yd", "2000yd", "4000yd", "6000yd"]);
    assert!(
        r.err.contains(
            "note: 8000yd and beyond: not reached in 30 s of flight (settings.max_time)\n"
        ),
        "{}",
        r.err
    );
}

#[test]
fn a_table_is_fact_lines_or_fails() {
    let r = std_run("lines-free", "table", &[]).ok();
    assert!(
        r.out
            .lines()
            .all(|l| l.starts_with('#') || l.contains(" = ")),
        "{}",
        r.out
    );
    // Notes go to stderr, each marked.
    assert!(r.err.lines().all(|l| l.starts_with("note: ")), "{}", r.err);
    // A table that depends on something free prints nothing.
    let free = ["--drop", "load.velocity"];
    let r = std_run("lines-free", "table", &free).fails_with("error: free\n");
    assert!(r.out.is_empty());
}

#[test]
fn a_range_of_one_point_has_one_row() {
    let r = std_run("one-row", "table", &["--range", "0..0yd"]).ok();
    assert_eq!(distances(&r), ["0yd"], "{}", r.out);
    let r = std_run("one-row", "table", &["--range", "500yd..500yd"]).ok();
    assert_eq!(distances(&r), ["500yd"], "{}", r.out);
}

#[test]
fn malformed_ranges_are_refused() {
    for (range, error) in [
        ("500..100yd", "must run upward"),
        ("100yd", "write a range like"),
        ("0..1s", "a length is needed"),
        ("-100..300yd", "cannot start behind the muzzle"),
        ("100...300yd", "write a range like"),
    ] {
        std_run("bad-range", "table", &[&format!("--range={range}")]).fails_with(error);
    }
    // A range starting with a minus is still a value, not an option.
    std_run("bad-range", "table", &["--range", "-100..300yd"])
        .fails_with("cannot start behind the muzzle");
}

#[test]
fn names_and_words_ignore_case() {
    std_run("case", "check", &[]).ok();
    let d = dir("case", &[]);
    run_in(
        &d,
        &[
            "check",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@STD",
        ],
    )
    .ok();
    std_run("case", "solve", &["--ask", "DISTANCE YD AT FAR ZERO"])
        .ok()
        .line("distance at far zero = ", "yd");
    std_run("case", "solve", &["--fact", "VELOCITY at 100YD = 2600FPS"]).ok();
    std_run("case", "solve", &["--ask", "distance mil at far zero"])
        .fails_with("mil is an angle, but a length is needed");
}

#[test]
fn a_range_may_mix_units() {
    // 100 m is 109.4 yd; rows every 50 yd from there, up to 300 yd.
    let r = std_run(
        "mixed",
        "table",
        &["--range", "100m..300yd", "--step", "50yd"],
    )
    .ok();
    let first: Vec<f64> = distances(&r).iter().map(|d| number(d)).collect();
    assert_eq!(first.len(), 4, "{}", r.out);
    assert!((first[0] - 109.361).abs() < 0.01, "{first:?}");
}

#[test]
fn unknown_columns_and_units_are_refused() {
    std_run("show", "table", &["--show", "drop in"]).fails_with("unknown column \"drop\"");
    std_run("show", "table", &["--show", ""]).fails_with("unknown column");
    std_run("show", "table", &["--show", "height furlong"]).fails_with("unknown unit");
}

#[test]
fn units_must_be_imperial_or_metric() {
    std_run("units", "solve", &["--units", "furlong"]).fails_with("possible values");
}

#[test]
fn output_cut_short_exits_quietly() {
    // The reading end is closed before the table is solved, so the first
    // write fails as it would after `| head -3` has read its lines.
    let d = dir("broken-pipe", &[]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_backsight"))
        .args([
            "table",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
        ])
        .current_dir(&d)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let o = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.is_empty(), "{err}");
    assert!(o.status.success(), "{:?}", o.status);
}

// ---- dope, zero, mpbr ----

#[test]
fn dope_needs_a_distance_past_the_muzzle() {
    std_run("dope", "dope", &["--at", "0yd"]).fails_with("not defined at the muzzle");
    std_run("dope", "dope", &["--at", "650"]).fails_with("has no unit");
    std_run("dope", "dope", &["--at", "1s"]).fails_with("a length is needed");
    std_run("dope", "dope", &["--at", "300yd,600yd"]).fails_with("unknown unit");
    std_run("dope", "dope", &["--at", "650yd+-5yd"]).fails_with("cannot have an uncertainty");
}

#[test]
fn dope_at_each_distance_given() {
    // Each --at gets its own lines, in the order given, none dropped.
    let elevations = |r: &Run| -> Vec<String> {
        facts(&r.out)
            .into_iter()
            .filter(|(s, _, _, _)| s.starts_with("elevation at"))
            .map(|(s, _, _, _)| s.to_owned())
            .collect()
    };
    let r = std_run("dope-each", "dope", &["--at", "300yd", "--at", "600yd"]).ok();
    assert_eq!(
        elevations(&r),
        ["elevation at 300yd", "elevation at 600yd"],
        "{}",
        r.out
    );
    let near = answer(&r, "elevation at 300yd");
    let far = answer(&r, "elevation at 600yd");
    assert!(near < far, "{}", r.out);
    // The same as asking for each alone.
    let one = std_run("dope-each", "dope", &["--at", "600yd"]).ok();
    assert_eq!(answer(&one, "elevation at 600yd"), far);
    let r = std_run("dope-each", "dope", &["--at", "600yd", "--at", "300yd"]).ok();
    assert_eq!(
        elevations(&r),
        ["elevation at 600yd", "elevation at 300yd"],
        "{}",
        r.out
    );
}

#[test]
fn dope_with_and_without_a_space_agree() {
    let a = std_run("dope-space", "dope", &["--at", "650yd"]).ok();
    let b = std_run("dope-space", "dope", &["--at", "650 yd"]).ok();
    assert_eq!(a.out, b.out);
}

#[test]
fn dope_far_out_still_answers() {
    let r = std_run("dope-far", "dope", &["--at", "3000yd"]).ok();
    let v = answer(&r, "velocity at 3000yd");
    assert!((600.0..900.0).contains(&v), "{}", r.out);
}

#[test]
fn dope_beyond_reach_is_none() {
    let r = std_run("dope-beyond", "dope", &["--at", "1e6yd"]).ok();
    for way in ["elevation", "windage"] {
        r.line(&format!("{way} at 1000000yd = none"), "not reached");
    }
}

#[test]
fn moving_the_zero_far_lobs_the_bullet() {
    let r = std_run("move-far", "zero", &["--move", "5000yd"]).ok();
    assert!(answer(&r, "dial this") > 600.0, "{}", r.out);
    r.line("moved: distance at far zero = ", "5000yd");
    std_run("move-0", "zero", &["--move", "0yd"]).fails_with("not defined at the muzzle");
}

#[test]
fn moving_the_zero_to_where_it_is_dials_nothing() {
    let r = std_run("move-same", "zero", &["--move", "100yd"]).ok();
    assert_eq!(answer(&r, "dial this"), 0.0, "{}", r.out);
}

#[test]
fn a_set_of_what_a_command_frees_is_freed_not_a_clash() {
    // mpbr and zero --move aim a second shot of their own, so a given
    // elevation stays a fact about the first and nothing is freed.
    let r = std_run(
        "freed-mpbr",
        "mpbr",
        &["--fact", "rifle.elevation := 1mil", "--vital", "8in"],
    )
    .ok();
    assert!(!r.err.contains("freed"), "{}", r.err);
    assert!(answer(&r, "the MPBR") > 200.0, "{}", r.out);
    let r = std_run(
        "freed-zero",
        "zero",
        &["--fact", "rifle.elevation := 1.2mil", "--move", "200yd"],
    )
    .ok();
    answer(&r, "dial this to move the zero to 200yd");
    let fit = [
        "--fact",
        "load.velocity := 2700fps",
        "--fact",
        "velocity at 100yd = 2600fps",
    ];
    let r = std_run("freed-fit", "fit velocity", &fit).ok();
    r.line("# fitted load.velocity", "given \"2700fps\" (--fact)");
    // --explain prints a solve command that solve accepts, which drops the
    // velocity after the user's facts.
    let mut explain = fit.to_vec();
    explain.push("--explain");
    let r = std_run("freed-fit", "fit velocity", &explain).ok();
    assert!(
        r.out.trim_end().ends_with("--fact \"drop load.velocity\""),
        "{}",
        r.out
    );
}

#[test]
fn the_vital_zone_must_be_a_positive_height() {
    for vital in ["0in", "-8in", "8in+-1"] {
        std_run("vital", "mpbr", &[&format!("--vital={vital}")]).fails_with("above zero");
    }
    std_run("vital", "mpbr", &["--vital", "8"]).fails_with("has no unit");
}

#[test]
fn a_tiny_vital_zone_is_a_narrow_band_around_the_top() {
    let r = std_run("vital-tiny", "mpbr", &["--vital", "0.01in"]).ok();
    let near = answer(&r, "near limit");
    let top = answer(&r, "distance at highest");
    let far = answer(&r, "the MPBR");
    assert!(near < top && top < far && far - near < 20.0, "{}", r.out);
}

#[test]
fn a_vital_zone_twice_the_sight_height_starts_at_the_muzzle() {
    for vital in ["3.8in", "100ft", "1km"] {
        let r = std_run("vital-big", "mpbr", &["--vital", vital]).ok();
        assert!(
            r.err.contains("note: the near limit is the muzzle"),
            "{}",
            r.err
        );
    }
}

#[test]
fn mpbr_in_metric() {
    std_run(
        "mpbr-metric",
        "mpbr",
        &["--units", "metric", "--vital", "20cm"],
    )
    .ok()
    .line("mpbr: distance at highest = ", "m +- ")
    .line("mpbr: height at 100m = ", "cm +- ")
    .line("mpbr: distance at falling to -10cm = ", "m +- ");
}

// ---- questions ----

#[test]
fn malformed_questions_are_refused() {
    for (ask, error) in [
        ("distance at mach 0", "must be above 0"),
        ("distance at mach inf", "must be above 0"),
        ("distance at mach NaN", "must be above 0"),
        (
            "distance at at far zero",
            "is not a point on the trajectory",
        ),
        ("distance mil at far zero", "a length is needed"),
        ("distance furlong at far zero", "unknown unit"),
        ("distance yd extra at far zero", "write a question as"),
        ("", "write a question as"),
    ] {
        std_run("bad-ask", "solve", &["--ask", ask]).fails_with(error);
    }
    std_run("bad-ask", "solve", &["--ask", "velocity at -1s"]).fails_with("behind");
}

#[test]
fn questions_about_places_never_reached_answer_none() {
    for ask in [
        "distance at mach 5",
        "distance at mach 1e9",
        "distance at rising to 1in",
        "distance at rising to -5in",
        "distance at falling to 1in",
        "velocity at 1e6s",
    ] {
        let r = std_run("never", "solve", &["--ask", ask]).ok();
        let line = r.out.lines().last().unwrap();
        assert!(
            line.ends_with(" = none # not reached in 30 s of flight (settings.max_time)"),
            "{line}"
        );
    }
}

#[test]
fn questions_at_extreme_places_are_answered() {
    let r = std_run(
        "extreme-ask",
        "solve",
        &[
            "--ask",
            "distance yd at falling to -1km",
            "--ask",
            "distance yd at mach 2.4",
            "--ask",
            "velocity fps at 0s",
            "--ask",
            "distance yd at 600yd",
            "--ask",
            "distance yd at apex",
        ],
    )
    .ok();
    assert!(answer(&r, "distance at falling to -1km") > 4000.0);
    assert!(answer(&r, "distance at mach 2.4") < 50.0);
    assert_eq!(answer(&r, "velocity at 0s"), 2710.0);
    assert_eq!(answer(&r, "distance at 600yd"), 600.0);
    assert!(answer(&r, "distance at apex") < 100.0);
}

#[test]
fn energy_needs_a_mass() {
    let d = dir("no-mass", &[]);
    run_in(
        &d,
        &[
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
            "energy at 100yd",
        ],
    )
    .fails_with("free: \"energy at 100yd\" (--ask): depends on mass\n")
    .fails_with("hint: mass: give load.mass");
}

// ---- observations and fitting ----

#[test]
fn facts_not_met_are_listed_with_what_the_bullet_did() {
    let first = "stopped: the first trajectory never got there\n";
    let hint = "hint: try another starting value or longer settings.max_time";
    let limit = "in 30 s of flight (settings.max_time)";
    // Each kind of fact is answered in its own quantity.
    std_run(
        "unmet-mach",
        "fit bc",
        &["--fact", "distance at mach 5 = 900yd"],
    )
    .fails_with(first)
    .fails_with("error: unmet\nunmet: ")
    .fails_with("\nunmet: \"distance at mach 5 = 900yd\" (--fact): mach: from 2.43 down to 0.4")
    .fails_with(limit)
    .fails_with(hint);
    // Nothing here needs a zero.
    bare_run(
        "unmet-rise",
        "solve",
        &[
            "--fact",
            "right at 100yd = 0in",
            "--fact",
            "distance at rising to 20ft = 600yd",
        ],
    )
    .fails_with("\nunmet: \"distance at rising to 20ft = 600yd\" (--fact): height: highest ");
    // As the hint says, another start can find it: about 0.9 degrees.
    bare_run(
        "unmet-rise",
        "solve",
        &[
            "--fact",
            "right at 100yd = 0in",
            "--fact",
            "distance at rising to 20ft = 600yd",
            "--fact",
            "rifle.elevation := 1deg+-5deg",
        ],
    )
    .ok()
    .line("rifle.elevation = ", "55.7moa");
    // Every one is listed: both halves of the zero, and the rest.
    let r = zeroed_run(
        "unmet-all",
        "solve",
        "10000yd",
        &[
            "--fact",
            "height at 40s = -5yd",
            "--fact",
            "time at energy=9000ft-lb = 1s",
            "--fact",
            "velocity at 300yd = 2000fps",
        ],
    )
    .fails_with("\nunmet: \"height at 10000yd = 0in\" (--fact): distance: farthest 60")
    .fails_with("\nunmet: \"right at 10000yd = 0in\" (--fact): distance: farthest 60")
    .fails_with("\nunmet: \"height at 40s = -5yd\" (--fact): time: followed for 30 s")
    .fails_with(
        "\nunmet: \"time at energy=9000ft-lb = 1s\" (--fact): energy: from 2283 ft-lb down",
    );
    assert_eq!(r.err.matches("at 10000yd").count(), 2, "{}", r.err);
    assert!(!r.err.contains("300yd"), "{}", r.err);
    // check says the same.
    zeroed_run("unmet-check", "check", "10000yd", &[])
        .fails_with(first)
        .fails_with("distance: farthest 60");
}

#[test]
fn a_distance_not_reached_gives_the_farthest_point_not_the_last() {
    // A headwind blows the falling bullet back: 6556 yd out at 60 s, but
    // 6303 yd at 100 s.
    let d = dir("blown-back", &[]);
    let farthest = |time: &str| -> f64 {
        let r = run_in(
            &d,
            &[
                "zero",
                "tikka.facts",
                "eldm-140.facts",
                "zero-100yd.facts",
                "@level",
                "@icao",
                "--fact",
                "wind.from_right := 0mph",
                "--fact",
                "wind.head := 20mph",
                "--fact",
                "height at 10000yd = 0in",
                "--fact",
                time,
            ],
        )
        .fails_with("farthest");
        let rest = r.err.split("farthest ").nth(1).unwrap();
        rest.split(' ').next().unwrap().parse().unwrap()
    };
    assert!(farthest("settings.max_time := 100s") >= farthest("settings.max_time := 60s"));
}

#[test]
fn a_dead_end_lists_every_fact_the_closest_fit_misses() {
    std_run(
        "dead-end",
        "fit bc",
        &["--fact", "elevation at 600yd = -5mil"],
    )
    .fails_with("error: unmet\n")
    .fails_with("\nstopped: no small change fits any better\n")
    .fails_with("\nunmet: \"height at 100yd = 0in\" (zero-100yd.facts:3): height: ")
    .fails_with("\nunmet: \"elevation at 600yd = -5mil\" (--fact): elevation: ")
    .fails_with("\nunmet: muzzle velocity \"2710fps +- 15\" (eldm-140.facts:5): muzzle velocity: ");
}

#[test]
fn a_bullet_that_starts_slow_never_slows_through_mach_1() {
    // events says a slow bullet starts below mach 1.2 and 1.0.
    std_run(
        "never-slow",
        "events",
        &["--fact", "load.velocity := 1100fps"],
    )
    .ok()
    .line("distance at mach 1.2 = none", "starts below it")
    .line("distance at mach 1 = none", "starts below it");
}

#[test]
fn malformed_observations_are_refused() {
    std_run("bad-obs", "solve", &["--fact", "elevation at 0yd = 1mil"]).fails_with("muzzle");
    // The zero alone cannot fix a BC as well as the aim.
    std_run("bad-obs", "fit bc", &[]).fails_with("free: the fitted BC: depends on BC");
    std_run(
        "bad-obs",
        "fit bc",
        &["--fact", "elevation at 600yd = -5mil"],
    )
    .fails_with("error: unmet");
}

#[test]
fn a_far_off_observation_fits_but_is_far_from_the_value_given() {
    let r = std_run(
        "far-off",
        "fit bc",
        &["--fact", "elevation at 600yd = 50mil"],
    )
    .ok();
    let line = r.out.lines().find(|l| l.contains("σ apart")).unwrap();
    let apart = line.split(", ").last().unwrap();
    let sigmas: f64 = apart
        .trim_end_matches("σ apart")
        .parse()
        .unwrap_or_else(|_| panic!("{line:?}"));
    assert!(sigmas > 100.0, "{line}");
}

#[test]
fn conflicting_observations_are_all_listed() {
    let r = std_run(
        "conflict",
        "fit bc",
        &[
            "--fact",
            "elevation at 600yd = 3.9mil+-0.05",
            "--fact",
            "elevation at 600yd = 5mil+-0.05",
        ],
    )
    .fails_with("\nunmet: \"elevation at 600yd = 3.9mil+-0.05\" (--fact): elevation: ")
    .fails_with("\nunmet: \"elevation at 600yd = 5mil+-0.05\" (--fact): elevation: ");
    // Halfway between the two, 0.55 mil from each: 11σ.
    assert_eq!(r.err.matches("(11.0σ off)").count(), 2, "{}", r.err);
}

#[test]
fn a_lobbed_shot_fits_only_from_a_steep_start() {
    // Facts of a real shot, landing at 600 yd after nearly a minute. From the
    // usual flat start they do not fit, and that must not be put down to the
    // facts alone; from a steep one they do.
    let facts = [
        "--fact",
        "right at 100yd = 0in",
        "--fact",
        "load.velocity := 2710fps",
        "--fact",
        "settings.max_time := 120s",
        "--fact",
        "height at 600yd = 0yd+-5yd",
        "--fact",
        "time at 600yd = 57.0s+-1s",
    ];
    bare_run("lobbed", "solve", &facts)
        .fails_with("\nunmet: \"time at 600yd = 57.0s+-1s\" (--fact): time: ")
        .fails_with(", not 57.000 s (")
        .fails_with("hint: try another starting value");
    let steep = [&facts[..], &["--fact", "rifle.elevation := 87.2deg+-1deg"]].concat();
    bare_run("lobbed", "solve", &steep)
        .ok()
        .line("# 8 facts, 6 unknowns", "");
}

#[test]
fn an_observation_too_loose_to_matter_leaves_the_unknown_free() {
    std_run(
        "loose",
        "fit bc",
        &["--fact", "elevation at 600yd = 3.9mil+-1000mil"],
    )
    .fails_with("free: the fitted BC: depends on BC");
}

#[test]
fn a_tight_observation_gives_a_tight_fit() {
    let r = std_run(
        "tight",
        "fit velocity",
        &["--fact", "velocity at 0yd = 2600fps+-0.1fps"],
    )
    .ok();
    assert_eq!(sigma(&r, "load.velocity"), "0.1");
}

#[test]
fn observations_at_events() {
    std_run(
        "at-events",
        "solve",
        &[
            "--drop",
            "load.velocity",
            "--fact",
            "time at near zero = 0.05s",
        ],
    )
    .ok();
    bare_run(
        "at-events",
        "solve",
        &[
            "--fact",
            "right at 100yd = 0in",
            "--fact",
            "distance at highest = 150yd",
        ],
    )
    .ok();
}

// ---- files ----

#[test]
fn an_empty_file_is_fine_to_check() {
    let d = dir("empty", &[("empty.facts", b"")]);
    run_in(&d, &["check", "empty.facts", "@std"])
        .ok()
        .line("Free", "6: an answer that depends on it fails")
        .line("muzzle velocity", "give load.velocity")
        .line("sight height", "give rifle.sight_height");
}

#[test]
fn a_byte_order_mark_and_windows_line_ends_are_read() {
    let d = dir("bom", &[("bom.facts", b"\xef\xbb\xbfload.drag = G7\r\n")]);
    let r = run_in(&d, &["check", "bom.facts"]).ok();
    assert!(!r.out.contains("load.drag: say G1 or G7"), "{}", r.out);
}

#[test]
fn unreadable_files_are_named() {
    let d = dir("unreadable", &[("bad.facts", b"load.drag = G7\xff\n")]);
    run_in(&d, &["check", "bad.facts"]).fails_with("bad.facts: stream did not contain valid UTF-8");
    run_in(&d, &["check", "."]).fails_with("Is a directory");
    run_in(&d, &["check", "missing.facts"]).fails_with("missing.facts");
    run_in(&d, &["check", "./@x"]).fails_with("./@x");
}

#[test]
fn the_same_file_twice_counts_each_fact_twice() {
    let d = dir("twice", &[]);
    let r = run_in(&d, &["check", "tikka.facts", "tikka.facts"]).ok();
    assert_eq!(
        r.out
            .matches("sight height \"1.9in\" (tikka.facts:2")
            .count(),
        2,
        "{}",
        r.out
    );
    // A model given twice is refused, with both places.
    run_in(&d, &["check", "eldm-140.facts", "eldm-140.facts"])
        .fails_with("load.drag is given twice")
        .fails_with("eldm-140.facts:2");
}

#[test]
fn fact_line_mistakes_are_refused() {
    for (text, error) in [
        (
            "load.drag = G7\nload.drag = G1\n",
            "load.drag is given twice",
        ),
        ("load.drag = G2\n", "must be G1 or G7"),
        ("load.bc = nan\n", "does not start with a number"),
        (
            "[load]\n",
            "x.facts:1: \"[load]\": write a fact as SUBJECT = VALUE",
        ),
        ("elevation = 3mil\n", "unknown key elevation"),
        (
            "elevation at 600 = 3mil\n",
            "is not a point on the trajectory",
        ),
        ("elevation at 600yd = 3\n", "no unit"),
    ] {
        let d = dir("facts-bad", &[("x.facts", text.as_bytes())]);
        run_in(&d, &["check", "x.facts"]).fails_with(error);
    }
}

#[test]
fn fact_line_forms_that_are_accepted() {
    for text in [
        "load.drag = G7\nload.bc = 0.3\n",
        "  load.drag   =   g7   # spaces anywhere\n\n",
        "load.drag=G7\r\nload.bc=0.3 # no spaces\r\n",
    ] {
        let d = dir("facts-ok", &[("x.facts", text.as_bytes())]);
        let r = run_in(&d, &["check", "x.facts"]).ok();
        assert!(
            !r.out.contains("Missing      load.drag"),
            "{text}\n{}",
            r.out
        );
    }
}

#[test]
fn unknown_presets_list_the_known_ones() {
    let d = dir("presets", &[]);
    run_in(&d, &["check", "@"])
        .fails_with("the presets are @level, @calm, @icao, @metro, @stp, @std");
    run_in(&d, &["check", "@nope"]).fails_with("unknown preset @nope");
}

#[test]
fn an_explained_command_survives_awkward_file_names() {
    let name = "my rifle $HOME \"q\" 'x'.facts";
    let d = dir("awkward", &[(name, TIKKA.as_bytes())]);
    let direct = run_in(
        &d,
        &["mpbr", name, "eldm-140.facts", "@std", "--vital", "8in"],
    )
    .ok();
    let explained = run_in(
        &d,
        &[
            "mpbr",
            name,
            "eldm-140.facts",
            "@std",
            "--vital",
            "8in",
            "--explain",
        ],
    )
    .ok();
    let words = shell_words(explained.out.trim());
    assert_eq!(words[0], "backsight");
    assert_eq!(words[2], name);
    let again = run_in(
        &d,
        &words[1..].iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .ok();
    let falling = again
        .out
        .lines()
        .find(|l| l.contains("falling to"))
        .unwrap();
    assert!(
        falling.contains(&format!(" = {}yd ", answer(&direct, "the MPBR"))),
        "{}",
        again.out
    );
}

/// Splits a command line the way a POSIX shell would, for double quotes and
/// backslash escapes.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = line.chars();
    let mut any = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => word.push(chars.next().unwrap()),
            '\'' if !quoted => {
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    word.push(c);
                }
                any = true;
            }
            ' ' if !quoted => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    words
}

#[test]
fn each_failure_has_its_own_exit_status() {
    let code = |rest: &[&str]| {
        let d = dir("status", &[]);
        let mut args = vec!["solve", "tikka.facts", "eldm-140.facts", "zero-100yd.facts"];
        args.extend_from_slice(rest);
        let o = Command::new(env!("CARGO_BIN_EXE_backsight"))
            .args(&args)
            .current_dir(&d)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        (o.status.code(), err.lines().next().map(str::to_owned))
    };
    let first = |s: &str| Some(s.to_string());
    assert_eq!(code(&["@std"]), (Some(0), None));
    // Input it can't read, like a mistake in the command line.
    assert_eq!(
        code(&["@std", "--fact", "load.bc := 0.3x"]),
        (Some(2), first("error: unreadable"))
    );
    // Facts the fit can't meet.
    assert_eq!(
        code(&["@std", "--fact", "rifle.elevation := 2mil+-0"]),
        (Some(1), first("error: unmet"))
    );
    // An answer that depends on something free: here, the weather.
    assert_eq!(
        code(&["@level", "@calm", "--ask", "height at 300yd"]),
        (Some(1), first("error: free"))
    );
    // Free unknowns no answer depends on are no failure.
    assert_eq!(code(&["@level", "@calm"]).0, Some(0));
}

// ---- --set, --free and --drop ----

#[test]
fn unknown_keys_list_every_key() {
    for (flag, value) in [("--drop", "load.colour"), ("--fact", "load.colour := red")] {
        std_run("keys", "check", &[flag, value])
            .fails_with("unknown key load.colour")
            .fails_with("settings: step, max_time");
    }
}

#[test]
fn malformed_fact_lines_are_refused() {
    std_run("set", "check", &["--fact", "load.bc"]).fails_with("write a fact as SUBJECT = VALUE");
    std_run("set", "check", &["--fact", "load.bc := =0.3"])
        .fails_with("does not start with a number");
    std_run("set", "check", &["--fact", "wind.from := a=b"]).fails_with("clock direction");
    std_run("set", "check", &["--fact", "load.bc 0.3 at 1yd"])
        .fails_with("write a fact as SUBJECT = VALUE");
}

#[test]
fn drops_come_after_facts() {
    // --drop is read after every --fact, so the BC is unknown.
    std_run(
        "contra",
        "check",
        &["--drop", "load.bc", "--fact", "load.bc := 0.3"],
    )
    .ok()
    .line("BC", "give load.bc");
}

#[test]
fn dropping_the_model_leaves_it_unset() {
    // The drag model is not solved for, so without it nothing is solved.
    std_run("unfree", "solve", &["--drop", "load.drag"]).fails_with("load.drag is not given");
    // A wind by speed and direction is dropped whole by either part.
    let r = std_run(
        "unfree",
        "check",
        &[
            "--fact",
            "wind.speed := 5mph",
            "--fact",
            "wind.from := 3 o'clock",
            "--drop",
            "wind.speed",
        ],
    )
    .ok();
    r.line("Free", "2");
}

#[test]
fn freeing_many_counts_them_all() {
    std_run(
        "many-free",
        "check",
        &[
            "--drop",
            "weather.temperature",
            "--drop",
            "weather.station_pressure",
            "--drop",
            "weather.humidity",
        ],
    )
    .ok()
    .line("Free", "3");
    bare_run("many-free", "check", &[]).ok().line("Free", "2");
}

#[test]
fn freeing_twice_is_the_same_as_once_with_a_note() {
    let once = std_run("free-twice", "check", &["--drop", "load.bc"]).ok();
    let twice = std_run(
        "free-twice",
        "check",
        &["--drop", "load.bc", "--drop", "load.bc"],
    )
    .ok();
    assert!(
        twice
            .err
            .ends_with("note: load.bc was not given, so there is nothing to drop\n"),
        "{}",
        twice.err
    );
    assert_eq!(once.out, twice.out);
}

#[test]
fn dropping_a_key_that_is_not_there_changes_nothing_but_says_so() {
    let plain = std_run("drop-absent", "check", &[]).ok();
    let dropped = std_run("drop-absent", "check", &["--drop", "weather.altitude"]).ok();
    assert_eq!(
        dropped.err,
        "note: weather.altitude was not given, so there is nothing to drop\n"
    );
    assert_eq!(dropped.out, plain.out);
}

#[test]
fn a_fit_that_misses_the_facts_is_the_same_error_everywhere() {
    // An exact elevation that misses the zero.
    let wrong = ["--fact", "rifle.elevation := 2mil+-0"];
    let commands: &[(&str, &[&str])] = &[
        ("solve", &[]),
        ("table", &[]),
        ("dope", &["--at", "300yd"]),
        ("events", &[]),
        ("zero", &[]),
    ];
    for (command, extra) in commands {
        let r = std_run("elev-zero", command, &[&wrong[..], extra].concat());
        // One labelled line each, for programs, and nothing on stdout.
        let labels: Vec<&str> = r
            .err
            .lines()
            .map(|l| l.split(": ").next().unwrap())
            .collect();
        assert_eq!(labels, ["error", "unmet", "stopped", "hint"], "{}", r.err);
        assert_eq!(r.out, "", "{command}");
        r.fails_with(
            "unmet: \"height at 100yd = 0in\" (zero-100yd.facts:3): height: 2.8 in, not 0.0 in",
        );
    }
}

#[test]
fn a_limit_hit_is_named_even_when_every_fact_is_nearly_met() {
    let facts = ["--fact", "velocity at 600yd = 2705fps+-1"];
    let r = std_run("at-limit", "fit bc", &facts)
        .fails_with("error: unmet\nstopped: BC hit its limit, ");
    assert!(!r.err.contains("\nunmet:"), "{}", r.err);
}

/// Prose is laid out a fact to a line, so the commands below, on the sample
/// files, fit an 80-column terminal without relying on its wrapping. A fact
/// not met, an answer that depends on something free, or input that can't be
/// read is kept on one line however long it is, for programs to read.
#[test]
fn prose_fits_in_eighty_columns() {
    let d = dir("width", &[]);
    let cases: &[&[&str]] = &[
        &["check", "tikka.facts"],
        &["check", "tikka.facts", "eldm-140.facts", "zero-100yd.facts"],
        &["check", "eldm-140.facts"],
        &["presets"],
        &["--help"],
        &["solve", "--help"],
        &["table", "--help"],
        &[
            "solve",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--fact",
            "rifle.elevation := 2mil",
        ],
        &[
            "fit",
            "velocity",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--fact",
            "velocity at 100yd = 2600fps",
        ],
        &[
            "zero",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--move",
            "200yd",
        ],
        &[
            "events",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
        ],
        &[
            "mpbr",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--vital",
            "0.01in",
        ],
        &[
            "dope",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "--at",
            "300yd",
        ],
        &[
            "solve",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--ask",
            "nowhere",
        ],
        &[
            "solve",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--ask",
            "distance at the moon",
        ],
        &["check", "tikka.facts", "--fact", "load.colour := red"],
        &["check", "tikka.facts", "--fact", "wind.from := 3furlong"],
        &["check", "tikka.facts", "@nowhere"],
        &[
            "table",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@std",
            "--show",
            "drop",
        ],
    ];
    for args in cases {
        let r = run_in(&d, args);
        let lines = r.out.lines().chain(r.err.lines());
        let labelled = |l: &&str| {
            ["unmet: ", "free: ", "unreadable: ", "note: "]
                .iter()
                .any(|p| l.starts_with(p))
        };
        for line in lines.filter(|l| !labelled(l)) {
            assert!(
                line.chars().count() <= 80,
                "{args:?} prints a line of {}:\n{line}",
                line.chars().count()
            );
        }
    }
}

// ---- weather, table spacing and hints ----

#[test]
fn sea_level_pressure_needs_an_altitude() {
    let d = dir("sea-level", &[]);
    run_in(
        &d,
        &[
            "solve",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@level",
            "@calm",
            "--fact",
            "weather.sea_level_pressure := 30inHg",
            "--fact",
            "weather.temperature := 15C",
            "--fact",
            "weather.humidity := 0%",
        ],
    )
    .fails_with("weather.sea_level_pressure needs weather.altitude");
}

#[test]
fn an_altitude_alone_is_noted_and_ignored() {
    let r = std_run(
        "altitude",
        "check",
        &["--fact", "weather.altitude := 5000ft"],
    )
    .ok();
    r.line("Free", "0: ready to solve");
    assert!(
        r.err
            .contains("note: weather.altitude is used only with weather.sea_level_pressure"),
        "{}",
        r.err
    );
}

#[test]
fn a_step_without_a_range_spaces_the_default_range() {
    let r = std_run("step-only", "table", &["--step", "250yd"]).ok();
    assert_eq!(distances(&r), ["100yd", "350yd", "600yd", "850yd"]);
}

#[test]
fn a_one_yard_step_gives_every_row() {
    let r = std_run(
        "one-yard",
        "table",
        &["--range", "0..100yd", "--step", "1yd"],
    )
    .ok();
    assert_eq!(distances(&r).len(), 101);
}

#[test]
fn hints_say_what_to_give_for_each_free_quantity() {
    let d = dir("hints", &[]);
    run_in(
        &d,
        &[
            "check",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@level",
            "@calm",
            "@icao",
            "--drop",
            "shot.look_angle",
        ],
    )
    .ok()
    .line("Free", "1: ")
    .line("look angle", "give shot.look_angle, or use @level");
    std_run("hints", "check", &["--drop", "rifle.sight_height"])
        .ok()
        .line("Free", "1 (one combination): ")
        .line("sight height", "give rifle.sight_height");
    run_in(
        &d,
        &[
            "check",
            "eldm-140.facts",
            "@std",
            "--fact",
            "rifle.sight_height := 1.9in",
        ],
    )
    .ok()
    .line("Free", "2: ")
    .line("elevation", "observe a zero, or drops")
    .line("azimuth", "observe a zero, or windage");
}

#[test]
fn freeing_nine_keys_gives_a_hint_for_each() {
    let mut rest = Vec::new();
    for key in [
        "load.bc",
        "load.velocity",
        "weather.temperature",
        "weather.station_pressure",
        "weather.humidity",
        "wind.from_right",
        "wind.head",
        "shot.look_angle",
        "rifle.sight_height",
    ] {
        rest.extend(["--drop", key]);
    }
    let r = std_run("nine", "check", &rest).ok();
    r.line("Free", "9: ");
    for hint in [
        "load.velocity, or observe a velocity",
        "load.bc, or observe at more distances",
        "rifle.sight_height",
        "shot.look_angle, or use @level",
        "a wind, use @calm, or observe windage",
        "the weather, or a preset",
        "@std gives a level shot, no wind and the ICAO atmosphere at once",
    ] {
        assert!(r.out.contains(hint), "{hint:?} in\n{}", r.out);
    }
}

// ---- more extremes through the command line ----

#[test]
fn dope_an_inch_from_the_muzzle() {
    // The bullet is still 1.9 in below the sight, an inch out: about 62° up.
    let r = std_run("dope-inch", "dope", &["--at", "1in", "--angle", "mil"]).ok();
    let up = answer(&r, "elevation at 1in");
    assert!((1080.0..1095.0).contains(&up), "{}", r.out);
    assert_eq!(answer(&r, "height at 1in"), -1.9);
    assert_eq!(answer(&r, "velocity at 1in"), 2710.0);
}

#[test]
fn a_two_thousand_yard_zero_is_determined() {
    let r = zeroed_run("zero-2000", "solve", "2000yd", &["--angle", "mil"]).ok();
    r.line("# 6 facts, 6 unknowns", "χ² 0.00");
    let elevation = answer(&r, "rifle.elevation");
    assert!((30.0..45.0).contains(&elevation), "{}", r.out);
}

#[test]
fn a_five_thousand_yard_zero_is_vague_but_known() {
    // The 15 fps spread in velocity and 5 % in BC spread the elevation over
    // 75 moa.
    let r = zeroed_run("zero-5000", "solve", "5000yd", &[]).ok();
    assert_eq!(sigma(&r, "rifle.elevation"), "74.66");
}

#[test]
fn observations_at_the_muzzle() {
    // The height at the muzzle is minus the sight height, so it fixes it.
    let r = std_run(
        "muzzle-obs",
        "solve",
        &[
            "--drop",
            "rifle.sight_height",
            "--fact",
            "height at 0yd = -1.9in",
        ],
    )
    .ok();
    assert_eq!(answer(&r, "rifle.sight_height"), 1.9);
    // A velocity at the muzzle is the muzzle velocity.
    let r = std_run(
        "muzzle-obs",
        "fit velocity",
        &["--fact", "velocity at 0yd = 2700fps"],
    )
    .ok();
    assert_eq!(answer(&r, "load.velocity"), 2700.0);
    r.line("# fitted load.velocity", "");
}

#[test]
fn fits_from_times_velocities_and_weather() {
    std_run(
        "fit-time",
        "fit bc",
        &[
            "--drop",
            "load.velocity",
            "--fact",
            "time at 700yd = 1s",
            "--fact",
            "velocity at 700yd = 1800fps",
        ],
    )
    .ok()
    .line("# fitted load.bc", "");
    let d = dir("fit-temp", &[]);
    let r = run_in(
        &d,
        &[
            "solve",
            "tikka.facts",
            "eldm-140.facts",
            "zero-100yd.facts",
            "@level",
            "@calm",
            "--fact",
            "weather.station_pressure := 29.92inHg",
            "--fact",
            "weather.humidity := 0%",
            "--drop",
            "weather.temperature",
            "--fact",
            "elevation at 1000yd = 9.5mil+-0.05",
        ],
    )
    .ok();
    r.line("weather.temperature = ", "F");
    r.line("# correlation ", "weather.temperature");
}

#[test]
fn shots_are_named_and_checked() {
    // A second shot aimed at 200 yd: its crossing is there, and the first
    // shot keeps its 100 yd zero.
    let r = std_run(
        "shots",
        "solve",
        &[
            "--fact",
            "shot moved changes rifle.elevation",
            "--fact",
            "moved: height at 200yd = 0in+-0",
            "--ask",
            "moved: height in at 200yd",
            "--ask",
            "height in at 200yd",
        ],
    )
    .ok();
    r.line("moved: rifle.elevation = ", "moa")
        .line("moved: height at 200yd = ", "0.0in")
        .line("height at 200yd = -", "in");
    std_run(
        "shots-unknown",
        "solve",
        &["--fact", "far: height at 200yd = 0in"],
    )
    .fails_with("there is no shot named far");
    std_run(
        "shots-twice",
        "solve",
        &[
            "--fact",
            "shot a changes rifle.elevation",
            "--fact",
            "shot a changes load.bc",
        ],
    )
    .fails_with("two shots named a");
    std_run(
        "shots-key",
        "solve",
        &["--fact", "shot a changes load.drag"],
    )
    .fails_with("a shot cannot change load.drag");
    std_run(
        "shots-usage",
        "solve",
        &["--fact", "shot a rifle.elevation"],
    )
    .fails_with("write a shot as shot NAME changes KEY");
    let many: Vec<String> = (0..4)
        .flat_map(|i| ["--fact".to_string(), format!("shot s{i} changes load.bc")])
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    std_run("shots-many", "solve", &many).fails_with("more than the limit of 3");
}
