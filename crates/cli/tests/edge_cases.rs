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

const TIKKA: &str = include_str!("../samples/tikka.toml");
const ELDM: &str = include_str!("../samples/eldm-140.toml");
const ZERO: &str = include_str!("../samples/zero-100yd.toml");

/// A fresh directory with the sample rifle and load, plus `files`.
fn dir(test: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("edge-{test}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("tikka.toml"), TIKKA).unwrap();
    std::fs::write(d.join("eldm-140.toml"), ELDM).unwrap();
    std::fs::write(d.join("zero-100yd.toml"), ZERO).unwrap();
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
    args.extend(["tikka.toml", "eldm-140.toml", "zero-100yd.toml", "@std"]);
    args.extend_from_slice(rest);
    run_in(&d, &args)
}

/// The same, with no zero: only `rest` says where the bullet went.
fn bare_run(test: &str, command: &str, rest: &[&str]) -> Run {
    let d = dir(test, &[]);
    let mut args: Vec<&str> = command.split(' ').collect();
    args.extend(["tikka.toml", "eldm-140.toml", "@std"]);
    args.extend_from_slice(rest);
    run_in(&d, &args)
}

/// The same, zeroed at `at` instead.
fn zeroed_run(test: &str, command: &str, at: &str, rest: &[&str]) -> Run {
    let d = dir(test, &[]);
    let height = format!("height 0in at {at}");
    let right = format!("right 0in at {at}");
    let mut args: Vec<&str> = command.split(' ').collect();
    args.extend(["tikka.toml", "eldm-140.toml", "@std"]);
    args.extend(["--observe", &height, "--observe", &right]);
    args.extend_from_slice(rest);
    run_in(&d, &args)
}

fn number_after(line: &str, label: &str) -> f64 {
    let rest = line
        .split(label)
        .nth(1)
        .unwrap_or_else(|| panic!("{label} in {line}"));
    rest.split_whitespace().next().unwrap().parse().unwrap()
}

/// The value of the answer line starting with `label`.
fn answer(r: &Run, label: &str) -> f64 {
    let line = r
        .out
        .lines()
        .map(str::trim_start)
        .find(|l| l.starts_with(label))
        .unwrap_or_else(|| panic!("no {label:?} in\n{}", r.out));
    number_after(line, label)
}

// ---- values ----

#[test]
fn values_that_are_not_finite_numbers_are_refused() {
    for (value, error) in [
        ("NaNfps", "does not start with a number"),
        ("inffps", "does not start with a number"),
        ("1e309fps", "is not a finite number"),
        ("", "does not start with a number"),
        ("fps", "does not start with a number"),
        ("2710,5fps", "unknown unit"),
        ("0x10fps", "unknown unit"),
    ] {
        std_run(
            "finite",
            "check",
            &["--set", &format!("load.velocity={value}")],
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
            &["--set", &format!("load.velocity={value}")],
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
            &["--set", &format!("load.velocity={value}")],
        )
        .ok()
        .line("Free", "0");
    }
    std_run("forms", "check", &["--set", "load.bc=.3"]).ok();
    std_run("forms", "check", &["--set", "load.bc=0.3+-200%"]).ok();
}

#[test]
fn a_clock_direction_has_hours_from_0_to_12() {
    for hour in ["13", "-1"] {
        std_run(
            "clock",
            "check",
            &[
                "--set",
                "wind.speed=5mph",
                "--set",
                &format!("wind.from={hour} o'clock"),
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
        let r = std_run("impossible", "solve", &["--set", set]);
        assert!(!r.ok, "{set} was accepted:\n{}", r.out);
    }
}

#[test]
fn refusals_name_the_key_and_what_is_allowed() {
    for (set, says) in [
        (
            "load.velocity=20000fps",
            "load.velocity = \"20000fps\" (--set) is out of range",
        ),
        ("settings.step=1mm", "settings.step = \"1mm\" (--set)"),
        ("wind.from_right=300mph", "from -223.69 mph to 223.69 mph"),
        ("shot.look_angle=400deg", "from -90 deg to 90 deg"),
        ("rifle.sight_height=10ft", "from -3.2808 ft to 3.2808 ft"),
        ("weather.altitude=30km", "from -1 km to 11 km"),
        ("settings.max_time=1000000s", "at most 300 s"),
    ] {
        let r = std_run("refusals", "check", &["--set", set]).fails_with(says);
        assert!(!r.err.contains("invalid input"), "{}", r.err);
    }
    std_run("refusals", "solve", &["--observe", "elevation 1mil at 0yd"])
        .fails_with("elevation at 0 yd (--observe): an angle is not defined at the muzzle");
    let mut many = Vec::new();
    for i in 1..=25 {
        many.push("--observe".to_string());
        many.push(format!("velocity 2600fps at {}yd", i * 10));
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
    let note = "8000 yd and beyond: not reached in 30 s of flight (settings.max_time)";
    r.line("4000", "±").line("6000", "±").line(note, "");
    assert!(r.out.matches("8000").count() == 1, "{}", r.out);
    // CSV has the same rows and stops after the same one, with the note kept
    // out of it.
    let r = std_run("table-reach", "table", &[&range[..], &["--csv"]].concat()).ok();
    let distances: Vec<&str> = r
        .out
        .lines()
        .map(|l| l.split(',').next().unwrap())
        .collect();
    assert_eq!(
        distances,
        ["distance_yd", "0.000", "2000.000", "4000.000", "6000.000"]
    );
    let last = r.out.lines().last().unwrap();
    assert!(last.contains("536"), "{last}");
    assert_eq!(r.err, format!("note: {note}\n"));
}

#[test]
fn a_csv_table_fails_like_the_text_table() {
    let r = std_run("csv-free", "table", &["--csv"]).ok();
    assert!(r.out.starts_with("distance_yd,"), "{}", r.out);
    assert!(r.out.lines().all(|l| l.contains(',')), "{}", r.out);
    // Nothing to say about a sound fit.
    assert_eq!(r.err, "");
    // A table that depends on something free is the same failure either way.
    let free = ["--free", "load.velocity"];
    let text = std_run("csv-free", "table", &free).fails_with("error: free\n");
    let csv = std_run("csv-free", "table", &[&free[..], &["--csv"]].concat());
    assert_eq!(csv.err, text.err);
    assert!(csv.out.is_empty() && text.out.is_empty());
}

#[test]
fn a_range_of_one_point_has_one_row() {
    let r = std_run("one-row", "table", &["--range", "0..0yd", "--csv"]).ok();
    assert_eq!(r.out.lines().count(), 2, "{}", r.out);
    let r = std_run("one-row", "table", &["--range", "500yd..500yd", "--csv"]).ok();
    assert_eq!(r.out.lines().count(), 2, "{}", r.out);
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
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@STD",
        ],
    )
    .ok();
    std_run("case", "solve", &["--ask", "DISTANCE YD AT FAR ZERO"])
        .ok()
        .line("distance at the far zero", "yd");
    std_run("case", "solve", &["--observe", "VELOCITY 2600FPS AT 100YD"]).ok();
    std_run("case", "solve", &["--ask", "distance mil at far zero"])
        .fails_with("mil is an angle, but a length is needed");
}

#[test]
fn a_range_may_mix_units() {
    // 100 m is 109.4 yd; rows every 50 yd from there, up to 300 yd.
    let r = std_run(
        "mixed",
        "table",
        &["--range", "100m..300yd", "--step", "50yd", "--csv"],
    )
    .ok();
    let first: Vec<f64> = r
        .out
        .lines()
        .skip(1)
        .map(|l| l.split(',').next().unwrap().parse().unwrap())
        .collect();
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
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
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
    // Each --at gets its own block, in the order given, none dropped.
    let r = std_run("dope-each", "dope", &["--at", "300yd", "--at", "600yd"]).ok();
    let headings: Vec<&str> = r.out.lines().filter(|l| l.ends_with(" yd")).collect();
    assert_eq!(headings, ["300 yd", "600 yd"], "{}", r.out);
    let ups: Vec<f64> = r
        .out
        .lines()
        .filter(|l| l.trim_start().starts_with("up"))
        .map(|l| number_after(l, "up"))
        .collect();
    assert_eq!(ups.len(), 2, "{}", r.out);
    assert!(ups[0] < ups[1], "{ups:?}");
    // The same as asking for each alone.
    let one = std_run("dope-each", "dope", &["--at", "600yd"]).ok();
    assert_eq!(answer(&one, "up"), ups[1]);
    let r = std_run("dope-each", "dope", &["--at", "600yd", "--at", "300yd"]).ok();
    let headings: Vec<&str> = r.out.lines().filter(|l| l.ends_with(" yd")).collect();
    assert_eq!(headings, ["600 yd", "300 yd"], "{}", r.out);
}

#[test]
fn dope_columns_line_up_across_blocks() {
    // Last digits, units, uncertainties and notes each share a column,
    // across every block, whatever the unit or the number of digits.
    let r = std_run("dope-align", "dope", &["--at", "500yd", "--at", "1000yd"]).ok();
    let rows: Vec<&str> = r.out.lines().filter(|l| l.contains('±')).collect();
    assert!(rows.len() >= 12, "{}", r.out);
    let column = |l: &str, c: char| l.char_indices().position(|(_, x)| x == c);
    let same = |f: &dyn Fn(&str) -> Option<usize>| {
        let at: Vec<usize> = rows.iter().filter_map(|l| f(l)).collect();
        assert!(at.windows(2).all(|w| w[0] == w[1]), "{at:?}\n{}", r.out);
    };
    same(&|l| column(l, '±'));
    same(&|l| l.find(" mil").map(|i| l[..i].chars().count()));
    // Each value's last digit is in one column.
    same(&|l| {
        let label = l.split_whitespace().next()?;
        let start = l.find(label)? + label.len();
        let value = l[start..].trim_start();
        let begin = l.len() - l[start..].trim_start().len();
        let number = value.split_whitespace().next()?;
        Some(begin + number.len())
    });
}

/// The character column of `c` in each line, asserting they are all the same.
fn same_column(lines: &[&str], at: impl Fn(&str) -> Option<usize>, out: &str) {
    let cols: Vec<usize> = lines.iter().filter_map(|l| at(l)).collect();
    assert_eq!(cols.len(), lines.len(), "{out}");
    assert!(cols.windows(2).all(|w| w[0] == w[1]), "{cols:?}\n{out}");
}

fn char_column(l: &str, i: Option<usize>) -> Option<usize> {
    i.map(|i| l[..i].chars().count())
}

#[test]
fn estimate_columns_line_up_whatever_the_unit() {
    // Units of different lengths (fps, lb/in², mil) leave ± in one column.
    let r = std_run(
        "estimate-align",
        "fit bc",
        &["--observe", "elevation 3.9mil at 600yd"],
    )
    .ok();
    let rows: Vec<&str> = r
        .out
        .lines()
        .filter(|l| {
            l.contains('±')
                && !l.trim_start().starts_with('±')
                && !l.trim_start().starts_with("fitted")
        })
        .collect();
    assert!(
        rows.len() >= 3 && rows.iter().any(|l| l.contains("lb/in²")),
        "{}",
        r.out
    );
    same_column(&rows, |l| char_column(l, l.find('±')), &r.out);
}

#[test]
fn a_mach_answer_keeps_its_uncertainty_in_line() {
    // A Mach number has no unit, but its ± still sits in the ± column.
    let r = std_run(
        "mach-align",
        "solve",
        &["--ask", "mach at 600yd", "--ask", "time s at 100yd"],
    )
    .ok();
    let rows: Vec<&str> = r
        .out
        .lines()
        .filter(|l| l.starts_with("    mach at") || l.starts_with("    time at"))
        .collect();
    assert_eq!(rows.len(), 2, "{}", r.out);
    same_column(&rows, |l| char_column(l, l.find('±')), &r.out);
}

#[test]
fn range_table_values_line_up_when_the_uncertainty_grows() {
    // ±10.9 up to ±103.1: the values and the ± still keep their columns.
    let r = std_run(
        "table-align",
        "table",
        &[
            "--range",
            "1000yd..1800yd",
            "--step",
            "200yd",
            "--show",
            "height in",
            "--show",
            "windage mil",
        ],
    )
    .ok();
    let rows: Vec<&str> = r
        .out
        .lines()
        .filter(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit()) && l.contains('±'))
        .collect();
    assert_eq!(rows.len(), 5, "{}", r.out);
    let has = |s: &str| rows.iter().any(|l| l.contains(s));
    assert!(has("±10.") && has("±103."), "{}", r.out);
    same_column(&rows, |l| char_column(l, l.find('±')), &r.out);
    same_column(&rows, |l| char_column(l, l.rfind('±')), &r.out);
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
    let v = answer(&r, "velocity");
    assert!((600.0..900.0).contains(&v), "{}", r.out);
}

#[test]
fn dope_beyond_reach_has_no_figure_in_the_other_unit() {
    let r = std_run("dope-beyond", "dope", &["--at", "1e6yd"]).ok();
    assert!(r.out.lines().any(|l| l == "1000000 yd"), "{}", r.out);
    for way in ["up", "right"] {
        let line = r
            .out
            .lines()
            .find(|l| l.trim_start().starts_with(way))
            .unwrap();
        assert!(
            line.contains(" none ") && line.contains("not reached"),
            "{line}"
        );
        // Imperial dials moa, with mil beside it.
        assert!(!line.contains("mil"), "{line}");
    }
    // Within reach, the figure in the other unit is still there.
    std_run("dope-within", "dope", &["--at", "650yd"])
        .ok()
        .line("up", "mil");
}

#[test]
fn moving_the_zero_far_lobs_the_bullet() {
    let r = std_run("move-far", "zero", &["--move", "5000yd"]).ok();
    r.line("Moved to 5000 yd", "dial up")
        .line("far zero", "5000 yd");
    std_run("move-0", "zero", &["--move", "0yd"]).fails_with("not defined at the muzzle");
}

#[test]
fn moving_the_zero_to_where_it_is_dials_nothing() {
    let r = std_run("move-same", "zero", &["--move", "100yd"]).ok();
    let line = r.out.lines().find(|l| l.contains("dial")).unwrap();
    assert!(line.contains(" 0.0 moa"), "{line}");
}

#[test]
fn a_set_of_what_a_command_frees_is_freed_not_a_clash() {
    // mpbr and zero --move aim a second shot of their own, so a given
    // elevation stays a fact about the first and nothing is freed.
    let r = std_run(
        "freed-mpbr",
        "mpbr",
        &["--set", "rifle.elevation=1mil", "--vital", "8in"],
    )
    .ok();
    assert!(!r.out.contains("freed"), "{}", r.out);
    r.line("MPBR", "yd");
    let r = std_run(
        "freed-zero",
        "zero",
        &["--set", "rifle.elevation=1.2mil", "--move", "200yd"],
    )
    .ok();
    r.line("Moved to 200 yd", "dial");
    let fit = [
        "--set",
        "load.velocity=2700fps",
        "--observe",
        "velocity 2600fps at 100yd",
    ];
    let r = std_run("freed-fit", "fit velocity", &fit).ok();
    r.line("fitted", "muzzle velocity")
        .line("given", "\"2700fps\" (--set)");
    // --explain still prints a solve command that solve accepts.
    let mut explain = fit.to_vec();
    explain.push("--explain");
    let r = std_run("freed-fit", "fit velocity", &explain).ok();
    assert!(!r.out.contains("--set"), "{}", r.out);
    // A --free the user typed still clashes with their --set.
    std_run(
        "freed-own",
        "fit velocity",
        &[&fit[..], &["--free", "load.velocity"]].concat(),
    )
    .fails_with("both --set and --free");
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
    let top = answer(&r, "highest point");
    let far = answer(&r, "MPBR");
    assert!(near < top && top < far && far - near < 20.0, "{}", r.out);
}

#[test]
fn a_vital_zone_twice_the_sight_height_starts_at_the_muzzle() {
    for vital in ["3.8in", "100ft", "1km"] {
        std_run("vital-big", "mpbr", &["--vital", vital])
            .ok()
            .line("near limit", "muzzle");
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
    .line("highest point", "10 cm above")
    .line("at 100 m", " cm ")
    .line("MPBR", " m ");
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
        let (_, why) = line.split_once(" none ").expect(line);
        assert_eq!(
            why.trim(),
            "not reached in 30 s of flight (settings.max_time)"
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
    assert!(answer(&r, "distance at falling to -1 km") > 4000.0);
    assert!(answer(&r, "distance at mach 2.4") < 50.0);
    assert_eq!(answer(&r, "velocity at 0 s"), 2710.0);
    assert_eq!(answer(&r, "distance at 600 yd"), 600.0);
    assert!(answer(&r, "distance at the apex") < 100.0);
}

#[test]
fn energy_needs_a_mass() {
    let d = dir("no-mass", &[]);
    run_in(
        &d,
        &[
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
        &["--observe", "distance 900yd at mach 5"],
    )
    .fails_with(first)
    .fails_with("error: unmet\nunmet: ")
    .fails_with("\nunmet: \"distance 900yd at mach 5\" (--observe): mach: from 2.43 down to 0.4")
    .fails_with(limit)
    .fails_with(hint);
    // Nothing here needs a zero.
    bare_run(
        "unmet-rise",
        "solve",
        &[
            "--observe",
            "right 0in at 100yd",
            "--observe",
            "distance 600yd at rising to 20ft",
        ],
    )
    .fails_with("\nunmet: \"distance 600yd at rising to 20ft\" (--observe): height: highest ");
    // As the hint says, another start can find it: about 0.9 degrees.
    bare_run(
        "unmet-rise",
        "solve",
        &[
            "--observe",
            "right 0in at 100yd",
            "--observe",
            "distance 600yd at rising to 20ft",
            "--set",
            "rifle.elevation=1deg+-5deg",
        ],
    )
    .ok()
    .line("elevation", "55.7 moa");
    // Every one is listed: both halves of the zero, and the rest.
    let r = zeroed_run(
        "unmet-all",
        "solve",
        "10000yd",
        &[
            "--observe",
            "height -5yd at 40s",
            "--observe",
            "time 1s at energy=9000ft-lb",
            "--observe",
            "velocity 2000fps at 300yd",
        ],
    )
    .fails_with("\nunmet: \"height 0in at 10000yd\" (--observe): distance: farthest 60")
    .fails_with("\nunmet: \"right 0in at 10000yd\" (--observe): distance: farthest 60")
    .fails_with("\nunmet: \"height -5yd at 40s\" (--observe): time: followed for 30 s")
    .fails_with(
        "\nunmet: \"time 1s at energy=9000ft-lb\" (--observe): energy: from 2283 ft-lb down",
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
                "tikka.toml",
                "eldm-140.toml",
                "zero-100yd.toml",
                "@level",
                "@icao",
                "--set",
                "wind.from_right=0mph",
                "--set",
                "wind.head=20mph",
                "--observe",
                "height 0in at 10000yd",
                "--set",
                time,
            ],
        )
        .fails_with("farthest");
        let rest = r.err.split("farthest ").nth(1).unwrap();
        rest.split(' ').next().unwrap().parse().unwrap()
    };
    assert!(farthest("settings.max_time=100s") >= farthest("settings.max_time=60s"));
}

#[test]
fn a_dead_end_lists_every_fact_the_closest_fit_misses() {
    std_run(
        "dead-end",
        "fit bc",
        &["--observe", "elevation -5mil at 600yd"],
    )
    .fails_with("error: unmet\n")
    .fails_with("\nstopped: no small change fits any better\n")
    .fails_with("\nunmet: \"height 0in at 100yd\" (zero-100yd.toml:5): height: ")
    .fails_with("\nunmet: \"elevation -5mil at 600yd\" (--observe): elevation: ")
    .fails_with("\nunmet: muzzle velocity \"2710fps+-15\" (eldm-140.toml:6): muzzle velocity: ");
}

#[test]
fn a_bullet_that_starts_slow_never_slows_through_mach_1() {
    // events says a slow bullet starts below mach 1.2 and 1.0.
    std_run("never-slow", "events", &["--set", "load.velocity=1100fps"])
        .ok()
        .line("transonic (mach 1.2)", "starts below it")
        .line("subsonic (mach 1.0)", "starts below it");
}

#[test]
fn malformed_observations_are_refused() {
    std_run("bad-obs", "solve", &["--observe", "elevation 1mil at 0yd"]).fails_with("muzzle");
    // The zero alone cannot fix a BC as well as the aim.
    std_run("bad-obs", "fit bc", &[]).fails_with("free: the fitted BC: depends on BC");
    std_run(
        "bad-obs",
        "fit bc",
        &["--observe", "elevation -5mil at 600yd"],
    )
    .fails_with("error: unmet");
}

#[test]
fn a_far_off_observation_fits_but_is_far_from_the_value_given() {
    let r = std_run(
        "far-off",
        "fit bc",
        &["--observe", "elevation 50mil at 600yd"],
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
            "--observe",
            "elevation 3.9mil+-0.05 at 600yd",
            "--observe",
            "elevation 5mil+-0.05 at 600yd",
        ],
    )
    .fails_with("\nunmet: \"elevation 3.9mil+-0.05 at 600yd\" (--observe): elevation: ")
    .fails_with("\nunmet: \"elevation 5mil+-0.05 at 600yd\" (--observe): elevation: ");
    // Halfway between the two, 0.55 mil from each: 11σ.
    assert_eq!(r.err.matches("(11.0σ off)").count(), 2, "{}", r.err);
}

#[test]
fn a_lobbed_shot_fits_only_from_a_steep_start() {
    // Facts of a real shot, landing at 600 yd after nearly a minute. From the
    // usual flat start they do not fit, and that must not be put down to the
    // facts alone; from a steep one they do.
    let facts = [
        "--observe",
        "right 0in at 100yd",
        "--set",
        "load.velocity=2710fps",
        "--set",
        "settings.max_time=120s",
        "--observe",
        "height 0yd+-5yd at 600yd",
        "--observe",
        "time 57.0s+-1s at 600yd",
    ];
    bare_run("lobbed", "solve", &facts)
        .fails_with("\nunmet: \"time 57.0s+-1s at 600yd\" (--observe): time: ")
        .fails_with(", not 57.000 s (")
        .fails_with("hint: try another starting value");
    let steep = [&facts[..], &["--set", "rifle.elevation=87.2deg+-1deg"]].concat();
    bare_run("lobbed", "solve", &steep)
        .ok()
        .line("8 facts, 6 unknowns", "");
}

#[test]
fn an_observation_too_loose_to_matter_leaves_the_unknown_free() {
    std_run(
        "loose",
        "fit bc",
        &["--observe", "elevation 3.9mil+-1000mil at 600yd"],
    )
    .fails_with("free: the fitted BC: depends on BC");
}

#[test]
fn a_tight_observation_gives_a_tight_fit() {
    let r = std_run(
        "tight",
        "fit velocity",
        &["--observe", "velocity 2600fps+-0.1fps at 0yd"],
    )
    .ok();
    r.line("fitted", "±0.1");
}

#[test]
fn observations_at_events() {
    std_run(
        "at-events",
        "solve",
        &[
            "--free",
            "load.velocity",
            "--observe",
            "time 0.05s at near zero",
        ],
    )
    .ok();
    bare_run(
        "at-events",
        "solve",
        &[
            "--observe",
            "right 0in at 100yd",
            "--observe",
            "distance 150yd at highest",
        ],
    )
    .ok();
}

// ---- files ----

#[test]
fn an_empty_file_is_fine_to_check() {
    let d = dir("empty", &[("empty.toml", b"")]);
    run_in(&d, &["check", "empty.toml", "@std"])
        .ok()
        .line("Free", "6: an answer that depends on it fails")
        .line("muzzle velocity", "give load.velocity")
        .line("sight height", "give rifle.sight_height");
}

#[test]
fn a_byte_order_mark_and_windows_line_ends_are_read() {
    let d = dir(
        "bom",
        &[("bom.toml", b"\xef\xbb\xbf[load]\r\ndrag = \"G7\"\r\n")],
    );
    let r = run_in(&d, &["check", "bom.toml"]).ok();
    assert!(!r.out.contains("load.drag: say G1 or G7"), "{}", r.out);
}

#[test]
fn unreadable_files_are_named() {
    let d = dir(
        "unreadable",
        &[("bad.toml", b"[load]\ndrag = \"G7\xff\"\n")],
    );
    run_in(&d, &["check", "bad.toml"]).fails_with("bad.toml: stream did not contain valid UTF-8");
    run_in(&d, &["check", "."]).fails_with("Is a directory");
    run_in(&d, &["check", "missing.toml"]).fails_with("missing.toml");
    run_in(&d, &["check", "./@x"]).fails_with("./@x");
}

#[test]
fn the_same_value_twice_is_refused_with_both_places() {
    let d = dir("twice", &[]);
    run_in(&d, &["check", "tikka.toml", "tikka.toml"])
        .fails_with("rifle.sight_height is given twice")
        .fails_with("tikka.toml:3");
}

#[test]
fn toml_mistakes_are_refused() {
    for (text, error) in [
        (
            "[load]\ndrag = \"G7\"\n[load]\nbc = \"0.3\"\n",
            "duplicate key",
        ),
        (
            "[load]\ndrag = \"G7\"\nbc = \"0.3\"\nbc = \"0.4\"\n",
            "duplicate key",
        ),
        ("[load]\ndrag = [\"G7\"]\n", "load.drag should be a string"),
        ("[load]\ndrag = \"G2\"\n", "must be G1 or G7"),
        ("[load]\nbc = nan\n", "does not start with a number"),
        ("[load]\nbc = \"nan\"\n", "does not start with a number"),
        ("[[observe]]\nelevation = \"3mil\"\n", "missing field `at`"),
        (
            "[[observe]]\nat = 600\nelevation = \"3mil\"\n",
            "is not a point on the trajectory",
        ),
        (
            "[observe]\nat = \"600yd\"\nelevation = \"3mil\"\n",
            "expected a sequence",
        ),
    ] {
        let d = dir("toml", &[("x.toml", text.as_bytes())]);
        run_in(&d, &["check", "x.toml"]).fails_with(error);
    }
}

#[test]
fn toml_forms_that_are_accepted() {
    for text in [
        "load.drag = \"G7\"\nload.bc = \"0.3\"\n",
        "[load]\ndrag = \"g7\"\n",
        "[load]\ndrag = \"G7\"\nbc = 0.3\n",
    ] {
        let d = dir("toml-ok", &[("x.toml", text.as_bytes())]);
        let r = run_in(&d, &["check", "x.toml"]).ok();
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
    let name = "my rifle $HOME \"q\" 'x'.toml";
    let d = dir("awkward", &[(name, TIKKA.as_bytes())]);
    let direct = run_in(
        &d,
        &["mpbr", name, "eldm-140.toml", "@std", "--vital", "8in"],
    )
    .ok();
    let explained = run_in(
        &d,
        &[
            "mpbr",
            name,
            "eldm-140.toml",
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
        falling.contains(&answer(&direct, "MPBR").to_string()),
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
        let mut args = vec!["solve", "tikka.toml", "eldm-140.toml", "zero-100yd.toml"];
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
        code(&["@std", "--set", "load.bc=0.3x"]),
        (Some(2), first("error: unreadable"))
    );
    // Facts the fit can't meet.
    assert_eq!(
        code(&["@std", "--set", "rifle.elevation=2mil+-0"]),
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
    for flag in ["--free", "--set", "--drop"] {
        let value = if flag == "--set" {
            "load.colour=red"
        } else {
            "load.colour"
        };
        std_run("keys", "check", &[flag, value])
            .fails_with("unknown key load.colour")
            .fails_with("settings: step, max_time");
    }
}

#[test]
fn malformed_set_flags_are_refused() {
    std_run("set", "check", &["--set", "load.bc"]).fails_with("write it as key=value");
    std_run("set", "check", &["--set", "load.bc==0.3"]).fails_with("does not start with a number");
    std_run("set", "check", &["--set", "wind.from=a=b"]).fails_with("clock direction");
}

#[test]
fn contradictory_flags_are_refused() {
    std_run(
        "contra",
        "check",
        &["--drop", "load.bc", "--set", "load.bc=0.3"],
    )
    .fails_with("load.bc is both --set and --drop");
}

#[test]
fn some_keys_cannot_be_freed() {
    for key in ["load.drag", "settings.step"] {
        std_run("unfree", "check", &["--free", key])
            .fails_with("not something the solver can find");
    }
    std_run("unfree", "check", &["--free", "wind.speed"])
        .fails_with("free wind.from_right, wind.head, or all of wind");
}

#[test]
fn freeing_many_counts_them_all() {
    std_run(
        "many-free",
        "check",
        &[
            "--free",
            "weather.temperature",
            "--free",
            "weather.station_pressure",
            "--free",
            "weather.humidity",
        ],
    )
    .ok()
    .line("Free", "3");
    bare_run("many-free", "check", &[]).ok().line("Free", "2");
}

#[test]
fn freeing_twice_is_the_same_as_once_with_a_note() {
    let once = std_run("free-twice", "check", &["--free", "load.bc"]).ok();
    let twice = std_run(
        "free-twice",
        "check",
        &["--free", "load.bc", "--free", "load.bc"],
    )
    .ok();
    twice.line("note", "load.bc was not given, so it is already unknown");
    let rest = |r: &Run| -> Vec<String> {
        r.out
            .lines()
            .filter(|l| !l.starts_with("note"))
            .map(String::from)
            .collect()
    };
    assert_eq!(rest(&once), rest(&twice));
}

#[test]
fn dropping_a_key_that_is_not_there_changes_nothing_but_says_so() {
    let plain = std_run("drop-absent", "check", &[]).ok();
    let dropped = std_run("drop-absent", "check", &["--drop", "weather.altitude"]).ok();
    dropped.line(
        "note",
        "weather.altitude was not given, so there is nothing to drop",
    );
    assert!(dropped.out.ends_with(&plain.out), "{}", dropped.out);
}

#[test]
fn a_fit_that_misses_the_facts_is_the_same_error_everywhere() {
    // An exact elevation that misses the zero.
    let wrong = ["--set", "rifle.elevation=2mil+-0"];
    let commands: &[(&str, &[&str])] = &[
        ("solve", &[]),
        ("table", &[]),
        ("table", &["--csv"]),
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
            "unmet: \"height 0in at 100yd\" (zero-100yd.toml:5): height: 2.8 in, not 0.0 in",
        );
    }
}

#[test]
fn a_limit_hit_is_named_even_when_every_fact_is_nearly_met() {
    let facts = ["--observe", "velocity 2705fps+-1 at 600yd"];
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
        &["check", "tikka.toml"],
        &["check", "tikka.toml", "eldm-140.toml", "zero-100yd.toml"],
        &["check", "eldm-140.toml"],
        &["presets"],
        &["--help"],
        &["solve", "--help"],
        &["table", "--help"],
        &[
            "solve",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--set",
            "rifle.elevation=2mil",
        ],
        &[
            "fit",
            "velocity",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--observe",
            "velocity 2600fps at 100yd",
        ],
        &[
            "zero",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--move",
            "200yd",
        ],
        &[
            "events",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
        ],
        &[
            "mpbr",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--vital",
            "0.01in",
        ],
        &[
            "dope",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "--at",
            "300yd",
        ],
        &[
            "solve",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--ask",
            "nowhere",
        ],
        &[
            "solve",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--ask",
            "distance at the moon",
        ],
        &["check", "tikka.toml", "--set", "load.colour=red"],
        &["check", "tikka.toml", "--set", "wind.from=3furlong"],
        &["check", "tikka.toml", "@nowhere"],
        &[
            "table",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@std",
            "--show",
            "drop",
        ],
    ];
    for args in cases {
        let r = run_in(&d, args);
        let lines = r.out.lines().chain(r.err.lines());
        let labelled = |l: &&str| {
            ["unmet: ", "free: ", "unreadable: "]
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
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@level",
            "@calm",
            "--set",
            "weather.sea_level_pressure=30inHg",
            "--set",
            "weather.temperature=15C",
            "--set",
            "weather.humidity=0%",
        ],
    )
    .fails_with("weather.sea_level_pressure needs weather.altitude");
}

#[test]
fn an_altitude_alone_is_noted_and_ignored() {
    std_run("altitude", "check", &["--set", "weather.altitude=5000ft"])
        .ok()
        .line(
            "note",
            "weather.altitude is used only with weather.sea_level_pressure",
        )
        .line("Free", "0: ready to solve");
}

#[test]
fn a_step_without_a_range_spaces_the_default_range() {
    let r = std_run("step-only", "table", &["--step", "250yd", "--csv"]).ok();
    let first: Vec<&str> = r
        .out
        .lines()
        .skip(1)
        .map(|l| l.split(',').next().unwrap())
        .collect();
    assert_eq!(first, ["100.000", "350.000", "600.000", "850.000"]);
}

#[test]
fn a_one_yard_step_gives_every_row() {
    let r = std_run(
        "one-yard",
        "table",
        &["--range", "0..100yd", "--step", "1yd", "--csv"],
    )
    .ok();
    assert_eq!(r.out.lines().count(), 1 + 101);
}

#[test]
fn hints_say_what_to_give_for_each_free_quantity() {
    let d = dir("hints", &[]);
    run_in(
        &d,
        &[
            "check",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@level",
            "@calm",
            "@icao",
            "--free",
            "shot.look_angle",
        ],
    )
    .ok()
    .line("Free", "1: ")
    .line("look angle", "give shot.look_angle, or use @level");
    std_run("hints", "check", &["--free", "rifle.sight_height"])
        .ok()
        .line("Free", "1 (one combination): ")
        .line("sight height", "give rifle.sight_height");
    run_in(
        &d,
        &[
            "check",
            "eldm-140.toml",
            "@std",
            "--set",
            "rifle.sight_height=1.9in",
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
        rest.extend(["--free", key]);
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
    let up = answer(&r, "up");
    assert!((1080.0..1095.0).contains(&up), "{}", r.out);
    assert_eq!(answer(&r, "height"), -1.9);
    assert_eq!(answer(&r, "velocity"), 2710.0);
}

#[test]
fn a_two_thousand_yard_zero_is_determined() {
    let r = zeroed_run("zero-2000", "solve", "2000yd", &["--angle", "mil"]).ok();
    r.line("6 facts, 6 unknowns", "χ² 0.00");
    let elevation = answer(&r, "elevation");
    assert!((30.0..45.0).contains(&elevation), "{}", r.out);
}

#[test]
fn a_five_thousand_yard_zero_is_vague_but_known() {
    // The 15 fps spread in velocity and 5 % in BC spread the elevation over
    // 75 moa.
    zeroed_run("zero-5000", "solve", "5000yd", &[])
        .ok()
        .line("elevation", "±74.66");
}

#[test]
fn observations_at_the_muzzle() {
    // The height at the muzzle is minus the sight height, so it fixes it.
    let r = std_run(
        "muzzle-obs",
        "solve",
        &[
            "--free",
            "rifle.sight_height",
            "--observe",
            "height -1.9in at 0yd",
        ],
    )
    .ok();
    assert_eq!(answer(&r, "sight height"), 1.9);
    // A velocity at the muzzle is the muzzle velocity.
    let r = std_run(
        "muzzle-obs",
        "fit velocity",
        &["--observe", "velocity 2700fps at 0yd"],
    )
    .ok();
    r.line("fitted", "muzzle velocity 2700 fps");
}

#[test]
fn fits_from_times_velocities_and_weather() {
    std_run(
        "fit-time",
        "fit bc",
        &[
            "--free",
            "load.velocity",
            "--observe",
            "time 1s at 700yd",
            "--observe",
            "velocity 1800fps at 700yd",
        ],
    )
    .ok()
    .line("fitted", "BC");
    let d = dir("fit-temp", &[]);
    let r = run_in(
        &d,
        &[
            "solve",
            "tikka.toml",
            "eldm-140.toml",
            "zero-100yd.toml",
            "@level",
            "@calm",
            "--set",
            "weather.station_pressure=29.92inHg",
            "--set",
            "weather.humidity=0%",
            "--free",
            "weather.temperature",
            "--observe",
            "elevation 9.5mil+-0.05 at 1000yd",
        ],
    )
    .ok();
    r.line("temperature", "");
    r.line("correlated", "temperature");
}

#[test]
fn shots_are_named_and_checked() {
    // A second shot aimed at 200 yd: its crossing is there, and the first
    // shot keeps its 100 yd zero.
    let r = std_run(
        "shots",
        "solve",
        &[
            "--shot",
            "moved changes rifle.elevation",
            "--observe",
            "moved: height 0in+-0 at 200yd",
            "--ask",
            "moved: height in at 200yd",
            "--ask",
            "height in at 200yd",
        ],
    )
    .ok();
    r.line("moved: elevation", "moa")
        .line("moved: height at 200 yd", "0.0 in")
        .line("height at 200 yd", "-");
    std_run(
        "shots-unknown",
        "solve",
        &["--observe", "far: height 0in at 200yd"],
    )
    .fails_with("there is no shot named far");
    std_run(
        "shots-twice",
        "solve",
        &[
            "--shot",
            "a changes rifle.elevation",
            "--shot",
            "a changes load.bc",
        ],
    )
    .fails_with("two shots named a");
    std_run("shots-key", "solve", &["--shot", "a changes load.drag"])
        .fails_with("a shot cannot change load.drag");
    std_run("shots-usage", "solve", &["--shot", "a rifle.elevation"])
        .fails_with("write a shot as NAME changes KEY");
    let many: Vec<String> = (0..4)
        .flat_map(|i| ["--shot".to_string(), format!("s{i} changes load.bc")])
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    std_run("shots-many", "solve", &many).fails_with("more than the limit of 3");
}
