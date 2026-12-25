// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the `backsight` command on real files and checks what it prints,
//! including against the core library called directly.
use backsight_core::*;
use std::path::PathBuf;
use std::process::Command;

struct Run {
    ok: bool,
    out: String,
    err: String,
}

/// A fresh directory holding `files`, for one test.
fn dir(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("zero.facts"), ZERO).unwrap();
    for (name, text) in files {
        std::fs::write(d.join(name), text).unwrap();
    }
    d
}

fn run(d: &PathBuf, args: &[&str]) -> Run {
    let o = Command::new(env!("CARGO_BIN_EXE_backsight"))
        .args(args)
        .current_dir(d)
        .output()
        .unwrap();
    Run {
        ok: o.status.success(),
        out: String::from_utf8(o.stdout).unwrap(),
        err: String::from_utf8(o.stderr).unwrap(),
    }
}

/// The names in the table of unknowns that `check` prints, in order.
fn unknowns(out: &str) -> Vec<&str> {
    out.lines()
        .skip_while(|l| !l.starts_with("Unknown"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .map(|l| l.trim().split("  ").next().unwrap())
        .collect()
}

/// Whether the table of unknowns says `fix` for `name`.
fn fixes(out: &str, name: &str, fix: &str) -> bool {
    out.lines().any(|l| {
        l.strip_prefix("  ")
            .and_then(|l| l.strip_prefix(name))
            .is_some_and(|rest| rest.starts_with("  ") && rest.trim() == fix)
    })
}

const RIFLE: &str = "# the rifle\nrifle.sight_height = 1.9 in\n";
const ZERO: &str = "height at 100 yd = 0 in\nright at 100 yd = 0 in\n";
const LOAD: &str =
    "load.drag = G7\nload.bc = 0.315\nload.mass = 140 gr\nload.velocity = 2710 fps\n";

/// The same rifle and load, zeroed, from the core library directly.
fn truth() -> Shot<'static, f64> {
    let bc = BallisticCoefficient::from_lb_in2(0.315);
    let air = Atmosphere::from_station_pressure(101_325.0, 288.15, 0.0).unwrap();
    let mut s = Shot::new(Drag::table(&G7, bc), units::feet_per_second(2710.0), air);
    s.sight_height_m = units::inches(1.9);
    s.elevation_rad = s.zero_elevation(units::yards(100.0), 0.0).unwrap();
    s
}

fn drop_mil(s: &Shot<f64>, yards: f64) -> f64 {
    let at = s.at_distance(units::yards(yards)).unwrap();
    units::to_mil(at.elevation_correction_rad().unwrap())
}

#[test]
fn table_matches_the_core_library() {
    let d = dir("table", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let r = run(
        &d,
        &[
            "table",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@level",
            "@calm",
            "@icao",
            "--range",
            "200..1000yd",
            "--step",
            "400yd",
            "--angle",
            "mil",
        ],
    );
    assert!(r.ok, "{}", r.err);
    let t = truth();
    assert_eq!(
        r.out
            .lines()
            .filter(|l| l.starts_with("elevation at"))
            .count(),
        3
    );
    for yards in [200.0, 600.0, 1000.0] {
        let speed =
            units::to_feet_per_second(t.at_distance(units::yards(yards)).unwrap().speed_mps());
        let (up, sigma) = fact(&r.out, &format!("elevation at {yards}yd"));
        // The zero has a 0.1 mil default σ, so the fit is exact but uncertain.
        assert!((number(up) - drop_mil(&t, yards)).abs() <= 0.005, "{up}");
        let v = number_of(&r.out, &format!("velocity at {yards}yd"));
        assert!((v - speed).abs() <= 0.5, "{v} vs {speed}");
        assert!(
            number(sigma.unwrap()) >= 0.1,
            "uncertainty is carried: {sigma:?}"
        );
    }
}

#[test]
fn fact_lines_replace_drop_and_ask() {
    let d = dir("facts", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    // --fact adds a line; := replaces; drop removes; ? asks.
    let r = run(
        &d,
        &[
            "solve",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "--fact",
            "load.bc := 0.3",
            "--fact",
            "? velocity at 500yd",
        ],
    );
    assert!(r.ok, "{}", r.err);
    assert!(
        r.err.contains("note: replaced load.bc = \"0.3\""),
        "{}",
        r.err
    );
    let slower = number_of(&r.out, "velocity at 500yd");
    let r = run(
        &d,
        &[
            "solve",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "--fact",
            "? velocity at 500yd",
        ],
    );
    assert!(number_of(&r.out, "velocity at 500yd") > slower, "{}", r.out);
    let r = run(
        &d,
        &[
            "solve",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "--fact",
            "drop right at 100yd",
        ],
    );
    assert!(r.out.contains("rifle.azimuth = free # "), "{}", r.out);
    let r = run(&d, &["solve", "rifle.facts", "--fact", "load.bc = 0.3 0.4"]);
    assert!(!r.ok && r.err.contains("--fact: load.bc: "), "{}", r.err);
}

#[test]
fn two_facts_about_one_input_both_count() {
    let d = dir("combine", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let velocity = |extra: &[&str]| {
        let r = run(&d, &args(&["solve"], extra));
        assert!(r.ok, "{}", r.err);
        fact(&r.out, "load.velocity").0.to_string()
    };
    // Two chronograph strings, 2700 and 2600 fps at ±20 each: halfway.
    let both = velocity(&[
        "--fact",
        "load.velocity := 2700fps +- 20",
        "--fact",
        "load.velocity = 2600fps +- 20",
    ]);
    assert_eq!(both, "2650fps");
    // Two exact values that differ can't both be met.
    let r = run(
        &d,
        &args(
            &["solve"],
            &[
                "--fact",
                "load.velocity := 2700fps +-0",
                "--fact",
                "load.velocity = 2600fps +-0",
            ],
        ),
    );
    assert!(!r.ok && r.err.starts_with("error: unmet\n"), "{}", r.err);
    // The model is chosen once.
    let r = run(&d, &args(&["solve"], &["--fact", "load.drag = G1"]));
    assert!(r.err.contains("load.drag is given twice"), "{}", r.err);
    // What solve prints reads back in as facts.
    let r = run(&d, &args(&["solve"], &[]));
    std::fs::write(d.join("solved.facts"), &r.out).unwrap();
    let again = run(&d, &args(&["solve"], &["solved.facts"]));
    assert!(again.ok, "{}", again.err);
    assert_eq!(
        number_of(&again.out, "load.bc"),
        number_of(&r.out, "load.bc")
    );
}

#[test]
fn bc_is_recovered_from_drops() {
    let t = truth();
    let day = format!(
        "weather.temperature = 15 C\nweather.station_pressure = 1013.25 hPa\nweather.humidity = 0 %\n\
         elevation at 600 yd = {:.6} mil +- 0.05\n\
         elevation at 1000 yd = {:.6} mil +- 0.05\n",
        drop_mil(&t, 600.0),
        drop_mil(&t, 1000.0)
    );
    let d = dir(
        "truing",
        &[
            ("rifle.facts", RIFLE),
            ("load.facts", LOAD),
            ("day.facts", &day),
        ],
    );
    let args = [
        "rifle.facts",
        "load.facts",
        "zero.facts",
        "day.facts",
        "@level",
        "@calm",
    ];
    let r = run(
        &d,
        &[&["solve"][..], &args, &["--drop", "load.bc"]].concat(),
    );
    assert!(r.ok, "{}", r.err);
    assert!(r.err.contains("note: dropped load.bc"), "{}", r.err);
    let bc = number_of(&r.out, "load.bc");
    assert!((bc - 0.315).abs() < 0.0015, "{}", r.out);
    assert!(
        r.out.starts_with("# 10 facts, 9 unknowns, χ² 0.00\n"),
        "{}",
        r.out
    );
}

#[test]
fn check_counts_what_is_free() {
    let d = dir("check", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let r = run(
        &d,
        &[
            "check",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@level",
            "@calm",
            "@icao",
        ],
    );
    assert!(
        r.ok && r.out.contains("Free         0: ready"),
        "{}{}",
        r.out,
        r.err
    );
    assert!(
        r.out.contains("look angle \"0deg +-0\" (@level)"),
        "{}",
        r.out
    );
    assert!(
        r.out
            .contains("sight height \"1.9 in\" (rifle.facts:2, +- 0.039in by default)")
    );

    let r = run(
        &d,
        &[
            "check",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@level",
            "@icao",
        ],
    );
    assert!(
        r.out.contains("crosswind") && r.out.contains("use @calm"),
        "{}",
        r.out
    );

    // One drop cannot separate velocity from BC.
    let one = "elevation at 600 yd = 4.0 mil\n";
    std::fs::write(d.join("one.facts"), one).unwrap();
    let args = [
        "rifle.facts",
        "load.facts",
        "zero.facts",
        "one.facts",
        "@level",
        "@calm",
        "@icao",
    ];
    let r = run(
        &d,
        &[
            &["check"][..],
            &args,
            &["--drop", "load.bc", "--drop", "load.velocity"],
        ]
        .concat(),
    );
    assert!(
        r.out
            .contains("Free         1 (one combination): an answer that depends on it fails")
            && fixes(
                &r.out,
                "muzzle velocity",
                "give load.velocity, or observe a velocity"
            )
            && fixes(&r.out, "BC", "give load.bc, or observe at more distances"),
        "{}",
        r.out
    );
    // Solving says so, and fails only for an answer that depends on it.
    let free = ["--drop", "load.bc", "--drop", "load.velocity"];
    let r = run(&d, &[&["solve"][..], &args, &free].concat());
    assert!(r.ok && r.out.contains("(2 free)"), "{}{}", r.out, r.err);
    let r = run(
        &d,
        &[&["solve"][..], &args, &free, &["--ask", "height at 600yd"]].concat(),
    );
    assert!(r.ok, "{}", r.err);
    let r = run(
        &d,
        &[
            &["solve"][..],
            &args,
            &free,
            &["--ask", "velocity at 600yd"],
        ]
        .concat(),
    );
    assert_eq!(
        r.err,
        "error: free\n\
         free: \"velocity at 600yd\" (--ask): depends on muzzle velocity, BC\n\
         hint: muzzle velocity: give load.velocity, or observe a velocity\n\
         hint: BC: give load.bc, or observe at more distances\n"
    );
    assert!(!r.ok && r.out.is_empty());
}

#[test]
fn facts_given_twice_count_twice() {
    let weather = "# weather\nweather.temperature = 41 F\nweather.station_pressure = 25.1 inHg\n";
    let sea = "weather.sea_level_pressure = 30.0 inHg\nweather.altitude = 1000 ft\n";
    let d = dir(
        "duplicates",
        &[
            ("rifle.facts", RIFLE),
            ("load.facts", LOAD),
            ("w.facts", weather),
            ("sea.facts", sea),
        ],
    );
    let r = run(
        &d,
        &[
            "solve",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "w.facts",
            "@icao",
        ],
    );
    // Both temperatures count, and the exact one from @icao wins, so the
    // other is not met.
    assert!(
        !r.ok && r.err.contains("unmet: temperature \"41 F\" (w.facts:2)"),
        "{}",
        r.err
    );

    let r = run(
        &d,
        &[
            "check",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "w.facts",
            "sea.facts",
        ],
    );
    assert!(r.err.contains("given two ways"), "{}", r.err);
}

#[test]
fn replacing_and_dropping_facts() {
    let d = dir("overrides", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let base = [
        "rifle.facts",
        "load.facts",
        "zero.facts",
        "@level",
        "@calm",
        "@icao",
    ];
    let r = run(
        &d,
        &[&["check"][..], &base, &["--fact", "load.bc := 0.300"]].concat(),
    );
    assert!(r.ok, "{}", r.err);
    assert_eq!(
        r.err,
        "note: replaced load.bc = \"0.300\" (was load.bc = \"0.315\" (load.facts:2))\n"
    );
    // A preset's value can be replaced the same way.
    let r = run(
        &d,
        &[
            &["check"][..],
            &base,
            &["--fact", "weather.temperature := 28 F"],
        ]
        .concat(),
    );
    assert!(
        r.err.contains("(@icao)") && r.err.contains("replaced"),
        "{}",
        r.err
    );

    let r = run(
        &d,
        &[&["check"][..], &base, &["--drop", "load.bc"]].concat(),
    );
    assert!(r.err.contains("note: dropped load.bc"), "{}", r.err);
    assert_eq!(
        unknowns(&r.out),
        ["BC", "elevation", "azimuth"],
        "{}",
        r.out
    );
    // Lines are read in order: --drop comes after every --fact.
    let r = run(
        &d,
        &[
            &["check"][..],
            &base,
            &["--fact", "load.bc := 0.3", "--drop", "load.bc"],
        ]
        .concat(),
    );
    assert!(r.ok, "{}", r.err);
    assert_eq!(unknowns(&r.out), ["BC", "elevation", "azimuth"]);
    let r = run(
        &d,
        &[
            &["check"][..],
            &base,
            &["--fact", "drop load.bc", "--fact", "load.bc = 0.3"],
        ]
        .concat(),
    );
    assert_eq!(unknowns(&r.out), ["elevation", "azimuth"], "{}", r.out);
}

#[test]
fn one_part_of_a_wind_can_be_replaced() {
    let wind = "wind.speed = 10 mph\nwind.from = 3 o'clock\n";
    let d = dir(
        "wind",
        &[
            ("rifle.facts", RIFLE),
            ("load.facts", LOAD),
            ("wind.facts", wind),
        ],
    );
    let args = [
        "rifle.facts",
        "load.facts",
        "zero.facts",
        "wind.facts",
        "@level",
        "@icao",
    ];
    let at_1000 = |extra: &[&str]| {
        let r = run(
            &d,
            &[
                &["table"][..],
                &args,
                extra,
                &["--range", "1000yd..1000yd"],
                &["--show", "elevation mil", "--show", "windage mil"],
            ]
            .concat(),
        );
        assert!(r.ok, "{}", r.err);
        (
            number_of(&r.out, "elevation at 1000yd"),
            number_of(&r.out, "windage at 1000yd"),
        )
    };
    let (up, right) = at_1000(&[]);
    assert!(
        right > 0.15,
        "wind from the right pushes left, so aim right: {right}"
    );
    // A 10 mph headwind instead of none: drift stays, drop grows.
    let (up2, right2) = at_1000(&["--fact", "wind.head := 10 mph"]);
    assert!((right2 - right).abs() <= 0.05, "{right} vs {right2}");
    assert!(up2 > up, "{up} vs {up2}");
}

#[test]
fn a_wind_by_speed_and_direction_is_two_facts() {
    let d = dir(
        "polar-wind",
        &[("rifle.facts", RIFLE), ("load.facts", LOAD)],
    );
    let base = ["rifle.facts", "load.facts", "zero.facts", "@level", "@icao"];
    let windage = |wind: &[&str]| {
        let r = run(
            &d,
            &[&["solve"][..], &base, wind, &["--ask", "windage at 500yd"]].concat(),
        );
        assert!(r.ok, "{}", r.err);
        r.out
    };
    // The same wind, given both ways, gives the same answer.
    let polar = windage(&[
        "--fact",
        "wind.speed := 10 mph",
        "--fact",
        "wind.from := 3 o'clock",
    ]);
    let parts = windage(&[
        "--fact",
        "wind.from_right := 10 mph",
        "--fact",
        "wind.head := 0 mph",
    ]);
    let answer = |out: &str| {
        out.lines()
            .find(|l| l.starts_with("windage at 500yd = "))
            .map(str::to_owned)
    };
    assert_eq!(answer(&polar), answer(&parts));
    // No wind at all, by speed, solves too. Exact, it is @calm; without a
    // ±, the speed has its default 1 m/s.
    let calm = windage(&[
        "--fact",
        "wind.speed := 0 mph +-0",
        "--fact",
        "wind.from := 9 o'clock +-0",
    ]);
    let none = windage(&["@calm"]);
    assert_eq!(answer(&calm), answer(&none));
    let rough_calm = windage(&[
        "--fact",
        "wind.speed := 0 mph",
        "--fact",
        "wind.from := 9 o'clock",
    ]);
    assert_ne!(answer(&rough_calm), answer(&none));
    let rough = windage(&[
        "--fact",
        "wind.speed := 10 mph +- 2",
        "--fact",
        "wind.from := 3 o'clock",
    ]);
    assert!(rough.contains("wind"), "{rough}");
}

#[test]
fn mistakes_point_at_the_line() {
    let bad = "# a load\nload.drag = G7\nload.velocity = 2710\n";
    let d = dir("mistakes", &[("rifle.facts", RIFLE), ("bad.facts", bad)]);
    let r = run(&d, &["check", "rifle.facts", "bad.facts"]);
    assert!(!r.ok);
    assert!(
        r.err.contains("bad.facts:3") && r.err.contains("has no unit"),
        "{}",
        r.err
    );
    let r = run(&d, &["check", "rifle.facts", "@nowhere"]);
    assert!(r.err.contains("unknown preset @nowhere"), "{}", r.err);
    let r = run(&d, &["check", "rifle.facts", "--fact", "load.bcc := 0.3"]);
    assert!(r.err.contains("unknown key load.bcc"), "{}", r.err);
}

#[test]
fn a_misread_observation_is_listed_as_not_met() {
    let t = truth();
    let mut day = String::new();
    for (yards, extra) in [(300.0, 0.0), (500.0, 0.0), (700.0, 2.0), (900.0, 0.0)] {
        day += &format!(
            "elevation at {yards} yd = {:.6} mil +- 0.05\n",
            drop_mil(&t, yards) + extra
        );
    }
    let d = dir(
        "misread",
        &[
            ("rifle.facts", RIFLE),
            ("load.facts", LOAD),
            ("day.facts", &day),
        ],
    );
    let r = run(
        &d,
        &[
            "solve",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "day.facts",
            "@level",
            "@calm",
            "@icao",
            "--drop",
            "load.bc",
        ],
    );
    assert!(!r.ok && r.out.is_empty(), "{}", r.out);
    assert!(
        r.err.starts_with("error: unmet\nunmet: ")
            && r.err
                .lines()
                .any(|l| l.contains("mil +- 0.05\" (day.facts:")),
        "{}",
        r.err
    );
}

/// The words of a command line as `--explain` prints it: plain words and
/// double-quoted ones with backslash escapes.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = line.trim().chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if quoted => word.extend(chars.next()),
            ' ' if !quoted => words.push(std::mem::take(&mut word)),
            c => word.push(c),
        }
    }
    words.push(word);
    words.retain(|w| !w.is_empty());
    words
}

/// The value and the uncertainty of the fact line about `subject`, as
/// written: `("2710fps", Some("15.0"))`.
fn fact<'a>(out: &'a str, subject: &str) -> (&'a str, Option<&'a str>) {
    let line = out
        .lines()
        .find(|l| l.split_once(" = ").is_some_and(|(s, _)| s == subject))
        .unwrap_or_else(|| panic!("no fact {subject:?} in\n{out}"));
    let rest = line.split_once(" = ").unwrap().1;
    let rest = rest.split_once(" # ").map_or(rest, |(body, _)| body);
    match rest.split_once(" +- ") {
        Some((v, s)) => (v, Some(s)),
        None => (rest, None),
    }
}

/// The number a value starts with: 2710 for "2710fps".
fn number(value: &str) -> f64 {
    let end = value
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(value.len());
    value[..end]
        .parse()
        .unwrap_or_else(|_| panic!("no number in {value:?}"))
}

/// The number in the fact line about `subject`.
fn number_of(out: &str, subject: &str) -> f64 {
    number(fact(out, subject).0)
}

const BASE: [&str; 6] = [
    "rifle.facts",
    "load.facts",
    "zero.facts",
    "@level",
    "@calm",
    "@icao",
];

fn args<'a>(head: &[&'a str], tail: &[&'a str]) -> Vec<&'a str> {
    [head, &BASE[..], tail].concat()
}

/// The same, zeroed at `at` instead of 100 yd: the zero is two facts.
fn zeroed_args(head: &[&str], at: &str, tail: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = head.iter().map(|s| s.to_string()).collect();
    all.extend(
        BASE.iter()
            .filter(|&&f| f != "zero.facts")
            .map(|s| s.to_string()),
    );
    for measure in ["height", "right"] {
        all.push("--fact".into());
        all.push(format!("{measure} at {at} = 0in"));
    }
    all.extend(tail.iter().map(|s| s.to_string()));
    all
}

fn strs(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

#[test]
fn zero_crossings_match_the_core_library() {
    let d = dir("zero", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let all = zeroed_args(
        &["solve"],
        "200 yd",
        &[
            "--ask",
            "distance mm at near zero",
            "--ask",
            "distance mm at far zero",
            "--ask",
            "height mm at highest",
        ],
    );
    let r = run(&d, &strs(&all));
    assert!(r.ok, "{}", r.err);
    let mut s = truth();
    s.elevation_rad = s.zero_elevation(units::yards(200.0), 0.0).unwrap();
    let mut f = s.fly().unwrap();
    let near = f.advance_to(Event::near_zero()).unwrap();
    let top = f.advance_to(Event::max_ordinate()).unwrap();
    let far = f.advance_to(Event::far_zero()).unwrap();
    let mm = |m: f64| m * 1000.0;
    let near_mm = number_of(&r.out, "distance at near zero");
    assert!((near_mm - mm(near.position_m.x)).abs() <= 2.0, "{near_mm}");
    let far_mm = number_of(&r.out, "distance at far zero");
    assert!((far_mm - mm(far.position_m.x)).abs() <= 2.0, "{far_mm}");
    let top_mm = number_of(&r.out, "height at highest");
    assert!((top_mm - mm(top.position_m.y)).abs() <= 1.0, "{top_mm}");

    // The zero command reports the same, with --move giving the new zero.
    let r = run(&d, &args(&["zero"], &["--move", "200 yd"]));
    assert!(r.ok, "{}", r.err);
    let near_yd = number_of(&r.out, "moved: distance at near zero");
    assert!(
        (near_yd - near.position_m.x / 0.9144).abs() <= 0.6,
        "{}",
        r.out
    );
    assert_eq!(number_of(&r.out, "moved: distance at far zero"), 200.0);
    // The 100 yd zero barely clears the line of sight, and says so.
    assert!(
        r.err.contains("note: the highest point is only"),
        "{}",
        r.err
    );
    assert!(r.err.contains("may not exist"), "{}", r.err);
    assert_eq!(fact(&r.out, "elevation at 200yd"), ("1.6moa", Some("0.3")));
    let r = run(
        &d,
        &args(&["zero"], &["--move", "200 yd", "--units", "metric"]),
    );
    assert_eq!(fact(&r.out, "elevation at 200yd").0, "0.47mil");
}

#[test]
fn mpbr_keeps_the_bullet_in_the_zone() {
    let d = dir("mpbr", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let r = run(&d, &args(&["mpbr"], &["--vital", "8 in"]));
    assert!(r.ok, "{}", r.err);
    let zero_yd = number_of(&r.out, "mpbr: distance at far zero");
    let mpbr_yd = number_of(&r.out, "mpbr: distance at falling to -4in");
    assert!(
        r.err.contains("note: the near limit is the muzzle"),
        "{}",
        r.err
    );

    // Zeroed where it says, the bullet peaks 4 in up and is 4 in down at the MPBR.
    let mut s = truth();
    s.elevation_rad = s.zero_elevation(units::yards(zero_yd), 0.0).unwrap();
    let top = s.fly().unwrap().advance_to(Event::max_ordinate()).unwrap();
    let low = s.at_distance(units::yards(mpbr_yd)).unwrap();
    // The zero is rounded to 1 yd, which moves the peak by about 0.05 in.
    assert!((top.position_m.y - units::inches(4.0)).abs() < units::inches(0.1));
    assert!((low.position_m.y + units::inches(4.0)).abs() < units::inches(0.3));
    // Sighted in at 100 yd, the bullet is where the report says.
    let at_100 = number_of(&r.out, "mpbr: height at 100yd");
    let there = s.at_distance(units::yards(100.0)).unwrap();
    assert!((there.position_m.y - units::inches(at_100)).abs() < units::inches(0.1));
    assert!(at_100 > 0.0 && at_100 <= 4.0, "{}", r.out);
}

/// Runs a recipe, then each `solve` command its `--explain` prints.
fn recipe_and_explained(d: &PathBuf, args: &[&str]) -> (String, Vec<String>) {
    let r = run(d, args);
    assert!(r.ok, "{args:?}: {}", r.err);
    let e = run(d, &[args, &["--explain"]].concat());
    assert!(e.ok, "{args:?} --explain: {}", e.err);
    let solved = e
        .out
        .lines()
        .map(|line| {
            let words = shell_words(line);
            assert_eq!(&words[..2], ["backsight", "solve"], "{line}");
            let words: Vec<&str> = words[1..].iter().map(String::as_str).collect();
            let s = run(d, &words);
            assert!(s.ok, "{line}: {}", s.err);
            s.out
        })
        .collect();
    (r.out, solved)
}

/// The facts of some output, without comments.
fn facts_of(out: &str) -> Vec<&str> {
    out.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_once(" # ").map_or(l, |(body, _)| body))
        .collect()
}

/// Asserts that every fact a recipe prints is one `solve` prints for the
/// command `--explain` gives, word for word, and that the counts agree:
/// a recipe is only a choice of questions.
fn recipe_is_solve(recipe: &str, solved: &str) {
    let all = facts_of(solved);
    for f in facts_of(recipe) {
        assert!(all.contains(&f), "{f:?} not in\n{solved}");
    }
    let counts = |out: &str| {
        out.lines()
            .find(|l| l.starts_with("# ") && l.contains(" unknown"))
            .map(str::to_owned)
    };
    assert_eq!(counts(recipe), counts(solved), "{recipe}");
}

/// Every fact a recipe prints is the answer `solve` gives to the question
/// it asked, so that the command `--explain` prints is a faithful starting
/// point.
#[test]
fn every_recipe_agrees_with_its_explained_solve() {
    let d = dir("explain", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    for system in [&[][..], &["--units", "metric"][..], &["--angle", "mil"][..]] {
        let one = |out: &str, solved: &[String]| {
            let [solved] = solved else {
                panic!("{solved:?}")
            };
            recipe_is_solve(out, solved);
        };
        for zero in ["100 yd", "300 yd"] {
            let tail = [&["--at", "650 yd", "--at", "150 yd"], system].concat();
            let all = zeroed_args(&["dope"], zero, &tail);
            let (out, solved) = recipe_and_explained(&d, &strs(&all));
            one(&out, &solved);
            assert_eq!(facts_of(&out).len(), 12, "{out}");
            if zero == "300 yd" {
                let (up, _) = fact(&out, "elevation at 150yd");
                assert!(
                    up.starts_with('-'),
                    "a far zero means dialling down near: {out}"
                );
            }
        }
        let tail = [&["--move", "200 yd"], system].concat();
        let (out, solved) = recipe_and_explained(&d, &args(&["zero"], &tail));
        one(&out, &solved);
        assert_eq!(facts_of(&out).len(), 9, "{out}");
        for vital in ["8 in", "3 in", "20 cm"] {
            let tail = [&["--vital", vital], system].concat();
            let (out, solved) = recipe_and_explained(&d, &args(&["mpbr"], &tail));
            one(&out, &solved);
            // The near limit is asked for only when the muzzle is below it.
            let n = if vital == "3 in" { 6 } else { 5 };
            assert_eq!(facts_of(&out).len(), n, "{out}");
        }
        let (out, solved) = recipe_and_explained(&d, &args(&["events"], system));
        one(&out, &solved);
        assert_eq!(facts_of(&out).len(), 8, "{out}");
        for (what, key, seen) in [
            ("velocity", "load.velocity", "velocity at 100 yd = 2600 fps"),
            ("bc", "load.bc", "elevation at 650 yd = 4.5 mil"),
        ] {
            let tail = [&["--fact", seen], system].concat();
            let (out, solved) = recipe_and_explained(&d, &args(&["fit", what], &tail));
            one(&out, &solved);
            assert!(out.contains(&format!("# fitted {key}; given ")), "{out}");
        }
    }
}

#[test]
fn dope_matches_the_core_library() {
    let d = dir("dope", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let t = truth();
    let moa_per_mil = 10.8 / std::f64::consts::PI;
    // Angles follow --units (moa with imperial, mil with metric) unless
    // --angle says otherwise.
    for (extra, scale, tolerance, unit) in [
        (&[][..], moa_per_mil, 0.051, "moa"),
        (&["--units", "metric"][..], 1.0, 0.006, "mil"),
        (&["--angle", "mil"][..], 1.0, 0.006, "mil"),
        (
            &["--units", "metric", "--angle", "moa"][..],
            moa_per_mil,
            0.051,
            "moa",
        ),
    ] {
        let at = [&["--at", "650 yd", "--at", "1000 yd"][..], extra].concat();
        let r = run(&d, &args(&["dope"], &at));
        assert!(r.ok, "{}", r.err);
        for yards in [650.0, 1000.0] {
            let (up, _) = fact(&r.out, &format!("elevation at {yards}yd"));
            let want = drop_mil(&t, yards) * scale;
            assert!(
                (number(up) - want).abs() < tolerance,
                "{up} at {yards}\n{}",
                r.out
            );
            assert!(up.ends_with(unit), "{up}");
        }
    }
}

#[test]
fn an_observation_at_an_event_is_data() {
    // Where the bullet went subsonic is enough to fit the BC.
    let t = truth();
    let subsonic = t
        .fly()
        .unwrap()
        .advance_to(Event::mach_below(1.0))
        .unwrap()
        .position_m
        .x;
    let d = dir("event", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let seen = format!("distance at subsonic = {:.3} m +- 5 m", subsonic);
    let r = run(&d, &args(&["fit", "bc"], &["--fact", &seen]));
    assert!(r.ok, "{}", r.err);
    let bc = number_of(&r.out, "load.bc");
    assert!((bc - 0.315).abs() < 0.002, "{}", r.out);

    let r = run(
        &d,
        &args(&["solve"], &["--fact", "distance at 900 yd = 900 yd"]),
    );
    assert!(!r.ok && r.err.contains("says nothing"), "{}", r.err);
    let r = run(&d, &args(&["solve"], &["--ask", "distance at the moon"]));
    assert!(
        !r.ok && r.err.contains("not a point on the trajectory"),
        "{}",
        r.err
    );
}

#[test]
fn drop_removes_given_values() {
    let d = dir("drop", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let r = run(&d, &args(&["check"], &["--drop", "load.bc"]));
    assert!(
        r.err
            .contains("note: dropped load.bc (was load.bc = \"0.315\""),
        "{}",
        r.err
    );
    // Without the zero, nothing fixes the aim.
    let bare = ["rifle.facts", "load.facts", "@level", "@calm", "@icao"];
    let r = run(&d, &[&["check"][..], &bare].concat());
    assert!(
        r.out.contains("Free         2") && fixes(&r.out, "elevation", "observe a zero, or drops"),
        "{}",
        r.out
    );
    // Below the line of sight all the way, there are no crossings.
    let tail = [
        "--fact",
        "rifle.elevation := 0.5 mil+-0",
        "--fact",
        "rifle.azimuth := 0mil+-0",
    ];
    let r = run(&d, &[&["events"][..], &bare, &tail].concat());
    assert!(r.ok, "{}", r.err);
    assert!(
        r.err
            .contains("note: the bullet never rises above the line of sight"),
        "{}",
        r.err
    );
}

#[test]
fn std_is_the_three_presets() {
    let d = dir("std", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let three = run(&d, &args(&["table"], &[]));
    let one = run(
        &d,
        &["table", "rifle.facts", "load.facts", "zero.facts", "@std"],
    );
    assert!(three.ok && one.ok, "{}{}", three.err, one.err);
    assert_eq!(three.out, one.out);
    let r = run(
        &d,
        &[
            "check",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "@icao",
        ],
    );
    // The same exact facts twice agree.
    assert!(r.ok && r.out.contains("Free         0"), "{}", r.err);
}

#[test]
fn check_reports_a_missing_drag_model() {
    let d = dir("nodrag", &[("rifle.facts", RIFLE)]);
    let r = run(&d, &["check", "rifle.facts", "zero.facts", "@std"]);
    assert!(r.ok, "{}", r.err);
    assert!(r.out.contains("Missing      load.drag"), "{}", r.out);
    assert_eq!(
        unknowns(&r.out),
        ["muzzle velocity", "BC", "elevation", "azimuth", "mass"],
        "{}",
        r.out
    );
    let r = run(
        &d,
        &[
            "check",
            "rifle.facts",
            "zero.facts",
            "@std",
            "--fact",
            "load.velocity := 2710 fps",
            "--fact",
            "load.bc := 0.3",
            "--fact",
            "load.mass := 140gr",
        ],
    );
    assert!(
        r.out.contains("Free         0, once load.drag is given"),
        "{}",
        r.out
    );
    let r = run(&d, &["solve", "rifle.facts", "@std"]);
    assert!(
        !r.ok && r.err.contains("load.drag is not given"),
        "{}",
        r.err
    );
}

#[test]
fn std_is_suggested_when_all_three_are_missing() {
    let d = dir("suggest", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let r = run(
        &d,
        &[
            "mpbr",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "--vital",
            "8 in",
        ],
    );
    assert!(
        !r.ok && r.err.contains("hint: @std gives a level shot"),
        "{}",
        r.err
    );
    let r = run(
        &d,
        &["check", "rifle.facts", "load.facts", "zero.facts", "@level"],
    );
    assert!(
        r.out.contains("use @calm") && !r.out.contains("@std"),
        "{}",
        r.out
    );
}

#[test]
fn values_need_no_space_before_the_unit() {
    let d = dir("spaces", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let table = |range: &[&str]| {
        let r = run(
            &d,
            &[
                &["table", "rifle.facts", "load.facts", "zero.facts", "@std"][..],
                range,
            ]
            .concat(),
        );
        assert!(r.ok, "{}", r.err);
        r.out
    };
    let tight = table(&["--range", "100yd..300yd", "--step", "100yd"]);
    assert_eq!(
        tight,
        table(&["--range", "100 yd..300 yd", "--step", "100 yd"])
    );
    assert_eq!(tight, table(&["--range", "100..300yd", "--step", "100yd"]));
    let rows = |out: &str| out.lines().filter(|l| l.starts_with("time at")).count();
    assert_eq!(rows(&tight), 3, "{tight}");
    // Without --step, a tenth of the range.
    assert_eq!(rows(&table(&["--range", "100yd..200yd"])), 11);
    let r = run(
        &d,
        &[
            "table",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "--range",
            "100yd..300yd step 100yd",
        ],
    );
    assert!(!r.ok && r.err.contains("--step"), "{}", r.err);

    let r = run(
        &d,
        &[
            "dope",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "--at",
            "650yd",
        ],
    );
    assert!(
        r.ok && r.out.contains("\nelevation at 650yd = "),
        "{}{}",
        r.out,
        r.err
    );
    let r = run(
        &d,
        &[
            "solve",
            "rifle.facts",
            "load.facts",
            "zero.facts",
            "@std",
            "--drop",
            "load.velocity",
            "--fact",
            "velocity at 100yd = 2600fps+-10fps",
        ],
    );
    assert!(r.ok, "{}", r.err);
}

#[test]
fn places_are_described_in_the_units_written() {
    let d = dir("written", &[("rifle.facts", RIFLE), ("load.facts", LOAD)]);
    let r = run(
        &d,
        &args(
            &["solve"],
            &[
                "--ask",
                "elevation at 600m",
                "--ask",
                "velocity at 250ms",
                "--ask",
                "time at falling to -0.5m",
            ],
        ),
    );
    assert!(r.ok, "{}", r.err);
    for label in [
        "elevation at 600m = ",
        "velocity at 250ms = ",
        "time at falling to -0.5m = ",
    ] {
        assert!(r.out.contains(label), "{label} in\n{}", r.out);
    }
}
