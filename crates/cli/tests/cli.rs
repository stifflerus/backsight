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
    std::fs::write(d.join("zero.toml"), ZERO).unwrap();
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

const RIFLE: &str = "[rifle]\nsight_height = \"1.9 in\"\n";
const ZERO: &str = "[[observe]]\nat = \"100 yd\"\nheight = \"0 in\"\nright = \"0 in\"\n";
const LOAD: &str =
    "[load]\ndrag = \"G7\"\nbc = \"0.315\"\nmass = \"140 gr\"\nvelocity = \"2710 fps\"\n";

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
    let d = dir("table", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let r = run(
        &d,
        &[
            "table",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "@level",
            "@calm",
            "@icao",
            "--csv",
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
    let rows: Vec<Vec<f64>> = r
        .out
        .lines()
        .skip(1)
        .map(|l| l.split(',').map(|x| x.parse().unwrap()).collect())
        .collect();
    assert_eq!(rows.len(), 3);
    for row in rows {
        let yards = row[0];
        let speed =
            units::to_feet_per_second(t.at_distance(units::yards(yards)).unwrap().speed_mps());
        // The zero has a 0.1 mil default σ, so the fit is exact but uncertain.
        assert!((row[1] - drop_mil(&t, yards)).abs() < 1e-4, "{row:?}");
        assert!((row[5] - speed).abs() < 1e-2, "{row:?}");
        assert!(row[2] >= 0.1, "uncertainty is carried: {row:?}");
    }
}

#[test]
fn bc_is_recovered_from_drops() {
    let t = truth();
    let day = format!(
        "[weather]\ntemperature = \"15 C\"\nstation_pressure = \"1013.25 hPa\"\nhumidity = \"0 %\"\n\
         [[observe]]\nat = \"600 yd\"\nelevation = \"{:.6} mil +- 0.05\"\n\
         [[observe]]\nat = \"1000 yd\"\nelevation = \"{:.6} mil +- 0.05\"\n",
        drop_mil(&t, 600.0),
        drop_mil(&t, 1000.0)
    );
    let d = dir(
        "truing",
        &[
            ("rifle.toml", RIFLE),
            ("load.toml", LOAD),
            ("day.toml", &day),
        ],
    );
    let args = [
        "rifle.toml",
        "load.toml",
        "zero.toml",
        "day.toml",
        "@level",
        "@calm",
    ];
    let r = run(
        &d,
        &[&["solve"][..], &args, &["--free", "load.bc"]].concat(),
    );
    assert!(r.ok, "{}", r.err);
    assert!(r.out.contains("freed       load.bc"), "{}", r.out);
    let line = r
        .out
        .lines()
        .find(|l| l.trim_start().starts_with("BC"))
        .unwrap();
    let bc: f64 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    assert!((bc - 0.315).abs() < 0.0015, "{line}");
    assert!(
        r.out.starts_with("freed") && r.out.contains("10 facts, 9 unknowns, χ² 0.00"),
        "{}",
        r.out
    );
}

#[test]
fn check_counts_what_is_free() {
    let d = dir("check", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let r = run(
        &d,
        &[
            "check",
            "rifle.toml",
            "load.toml",
            "zero.toml",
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
    assert!(r.out.contains("look angle \"0 deg +-0\" (@level)"));
    assert!(
        r.out
            .contains("sight height \"1.9 in\" (rifle.toml:2, a prior)")
    );

    let r = run(
        &d,
        &[
            "check",
            "rifle.toml",
            "load.toml",
            "zero.toml",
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
    let one = "[[observe]]\nat = \"600 yd\"\nelevation = \"4.0 mil\"\n";
    std::fs::write(d.join("one.toml"), one).unwrap();
    let args = [
        "rifle.toml",
        "load.toml",
        "zero.toml",
        "one.toml",
        "@level",
        "@calm",
        "@icao",
    ];
    let r = run(
        &d,
        &[
            &["check"][..],
            &args,
            &["--free", "load.bc", "--free", "load.velocity"],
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
    let free = ["--free", "load.bc", "--free", "load.velocity"];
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
fn facts_given_twice_are_errors() {
    let weather = "[weather]\ntemperature = \"41 F\"\nstation_pressure = \"25.1 inHg\"\n";
    let sea = "[weather]\nsea_level_pressure = \"30.0 inHg\"\naltitude = \"1000 ft\"\n";
    let d = dir(
        "duplicates",
        &[
            ("rifle.toml", RIFLE),
            ("load.toml", LOAD),
            ("w.toml", weather),
            ("sea.toml", sea),
        ],
    );
    let r = run(
        &d,
        &[
            "check",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "w.toml",
            "@icao",
        ],
    );
    assert!(!r.ok);
    assert!(
        r.err.contains("weather.temperature is given twice"),
        "{}",
        r.err
    );
    assert!(
        r.err.contains("(w.toml:2)") && r.err.contains("(@icao)"),
        "{}",
        r.err
    );

    let r = run(
        &d,
        &[
            "check",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "w.toml",
            "sea.toml",
        ],
    );
    assert!(r.err.contains("given two ways"), "{}", r.err);
}

#[test]
fn set_replaces_and_free_removes() {
    let d = dir("overrides", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let base = [
        "rifle.toml",
        "load.toml",
        "zero.toml",
        "@level",
        "@calm",
        "@icao",
    ];
    let r = run(
        &d,
        &[&["check"][..], &base, &["--set", "load.bc=0.300"]].concat(),
    );
    assert!(r.ok, "{}", r.err);
    assert!(
        r.out
            .contains("overridden  load.bc = \"0.300\" (was load.bc = \"0.315\" (load.toml:3))"),
        "{}",
        r.out
    );
    // A preset's value can be replaced the same way.
    let r = run(
        &d,
        &[
            &["check"][..],
            &base,
            &["--set", "weather.temperature=28 F"],
        ]
        .concat(),
    );
    assert!(
        r.out.contains("(@icao)") && r.out.contains("overridden"),
        "{}",
        r.out
    );

    let r = run(
        &d,
        &[&["check"][..], &base, &["--free", "load.bc"]].concat(),
    );
    assert!(r.out.contains("freed       load.bc"), "{}", r.out);
    assert_eq!(
        unknowns(&r.out),
        ["BC", "elevation", "azimuth"],
        "{}",
        r.out
    );

    let r = run(
        &d,
        &[
            &["check"][..],
            &base,
            &["--set", "load.bc=0.3", "--free", "load.bc"],
        ]
        .concat(),
    );
    assert!(
        !r.ok && r.err.contains("both --set and --free"),
        "{}",
        r.err
    );
    let r = run(
        &d,
        &[&["check"][..], &base, &["--free", "settings.step"]].concat(),
    );
    assert!(
        !r.ok && r.err.contains("not something the solver can find"),
        "{}",
        r.err
    );
}

#[test]
fn one_part_of_a_wind_can_be_replaced() {
    let wind = "[wind]\nspeed = \"10 mph\"\nfrom = \"3 o'clock\"\n";
    let d = dir(
        "wind",
        &[
            ("rifle.toml", RIFLE),
            ("load.toml", LOAD),
            ("wind.toml", wind),
        ],
    );
    let args = [
        "rifle.toml",
        "load.toml",
        "zero.toml",
        "wind.toml",
        "@level",
        "@icao",
    ];
    let csv = |extra: &[&str]| {
        let r = run(
            &d,
            &[
                &["table"][..],
                &args,
                extra,
                &["--csv", "--range", "500yd..500yd"],
            ]
            .concat(),
        );
        assert!(r.ok, "{}", r.err);
        let row: Vec<f64> = r
            .out
            .lines()
            .nth(1)
            .unwrap()
            .split(',')
            .map(|x| x.parse().unwrap())
            .collect();
        (row[1], row[3])
    };
    let (up, right) = csv(&[]);
    assert!(
        right > 0.5,
        "wind from the right pushes left, so aim right: {right}"
    );
    // A 10 mph headwind instead of none: drift stays, drop grows.
    let (up2, right2) = csv(&["--set", "wind.head=10 mph"]);
    assert!((right2 - right).abs() < 0.05, "{right} vs {right2}");
    assert!(up2 > up, "{up} vs {up2}");
}

#[test]
fn a_wind_by_speed_and_direction_is_two_facts() {
    let d = dir("polar-wind", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let base = ["rifle.toml", "load.toml", "zero.toml", "@level", "@icao"];
    let windage = |wind: &[&str]| {
        let r = run(
            &d,
            &[&["solve"][..], &base, wind, &["--ask", "windage at 500yd"]].concat(),
        );
        assert!(r.ok, "{}", r.err);
        r.out
    };
    // The same wind, given both ways, gives the same answer.
    let polar = windage(&["--set", "wind.speed=10 mph", "--set", "wind.from=3 o'clock"]);
    let parts = windage(&[
        "--set",
        "wind.from_right=10 mph",
        "--set",
        "wind.head=0 mph",
    ]);
    let answer = |out: &str| {
        out.lines()
            .find(|l| l.contains("windage at 500"))
            .map(str::to_owned)
    };
    assert_eq!(answer(&polar), answer(&parts));
    // No wind at all, by speed, solves too. Exact, it is @calm; without a
    // ±, the speed has its default 1 m/s.
    let calm = windage(&[
        "--set",
        "wind.speed=0 mph +-0",
        "--set",
        "wind.from=9 o'clock +-0",
    ]);
    let none = windage(&["@calm"]);
    assert_eq!(answer(&calm), answer(&none));
    let rough_calm = windage(&["--set", "wind.speed=0 mph", "--set", "wind.from=9 o'clock"]);
    assert_ne!(answer(&rough_calm), answer(&none));
    let rough = windage(&[
        "--set",
        "wind.speed=10 mph +- 2",
        "--set",
        "wind.from=3 o'clock",
    ]);
    assert!(rough.contains("wind"), "{rough}");
}

#[test]
fn mistakes_point_at_the_line() {
    let bad = "[load]\ndrag = \"G7\"\nvelocity = 2710\n";
    let d = dir("mistakes", &[("rifle.toml", RIFLE), ("bad.toml", bad)]);
    let r = run(&d, &["check", "rifle.toml", "bad.toml"]);
    assert!(!r.ok);
    assert!(
        r.err.contains("bad.toml:3") && r.err.contains("has no unit"),
        "{}",
        r.err
    );
    let r = run(&d, &["check", "rifle.toml", "@nowhere"]);
    assert!(r.err.contains("unknown preset @nowhere"), "{}", r.err);
    let r = run(&d, &["check", "rifle.toml", "--set", "load.bcc=0.3"]);
    assert!(r.err.contains("unknown key load.bcc"), "{}", r.err);
}

#[test]
fn a_misread_observation_is_listed_as_not_met() {
    let t = truth();
    let mut day = String::new();
    for (yards, extra) in [(300.0, 0.0), (500.0, 0.0), (700.0, 2.0), (900.0, 0.0)] {
        day += &format!(
            "[[observe]]\nat = \"{yards} yd\"\nelevation = \"{:.6} mil +- 0.05\"\n",
            drop_mil(&t, yards) + extra
        );
    }
    let d = dir(
        "misread",
        &[
            ("rifle.toml", RIFLE),
            ("load.toml", LOAD),
            ("day.toml", &day),
        ],
    );
    let r = run(
        &d,
        &[
            "solve",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "day.toml",
            "@level",
            "@calm",
            "@icao",
            "--free",
            "load.bc",
        ],
    );
    assert!(!r.ok && r.out.is_empty(), "{}", r.out);
    assert!(
        r.err.starts_with("error: unmet\nunmet: ")
            && r.err
                .lines()
                .any(|l| l.contains("mil +- 0.05 at 700 yd\" (day.toml:")),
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

/// The number after `label` on its line of output.
fn number_after(out: &str, label: &str) -> f64 {
    let line = out
        .lines()
        .find(|l| l.trim_start().starts_with(label))
        .unwrap_or_else(|| panic!("no line starting {label:?} in\n{out}"));
    line.trim_start()[label.len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap_or_else(|_| panic!("no number after {label:?} in {line:?}"))
}

const BASE: [&str; 6] = [
    "rifle.toml",
    "load.toml",
    "zero.toml",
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
            .filter(|&&f| f != "zero.toml")
            .map(|s| s.to_string()),
    );
    for measure in ["height", "right"] {
        all.push("--observe".into());
        all.push(format!("{measure} 0in at {at}"));
    }
    all.extend(tail.iter().map(|s| s.to_string()));
    all
}

fn strs(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

#[test]
fn zero_crossings_match_the_core_library() {
    let d = dir("zero", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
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
    let near_mm = number_after(&r.out, "distance at the near zero");
    assert!((near_mm - mm(near.position_m.x)).abs() <= 2.0, "{near_mm}");
    let far_mm = number_after(&r.out, "distance at the far zero");
    assert!((far_mm - mm(far.position_m.x)).abs() <= 2.0, "{far_mm}");
    let top_mm = number_after(&r.out, "height at the highest point");
    assert!((top_mm - mm(top.position_m.y)).abs() <= 1.0, "{top_mm}");

    // The zero command reports the same, with --move giving the new zero.
    let r = run(&d, &args(&["zero"], &["--move", "200 yd"]));
    assert!(r.ok, "{}", r.err);
    let moved = &r.out[r.out.find("Moved to 200 yd").unwrap()..];
    let near_yd = number_after(moved, "near zero");
    assert!(
        (near_yd - near.position_m.x / 0.9144).abs() <= 0.6,
        "{moved}"
    );
    assert!(number_after(moved, "far zero") == 200.0, "{moved}");
    // The 100 yd zero barely clears the line of sight, and says so.
    assert!(r.out.contains("may not exist"), "{}", r.out);
    assert!(r.out.contains("dial up 1.6 moa"), "{}", r.out);
    assert!(r.out.contains("(0.47 mil)"), "{}", r.out);
    let r = run(
        &d,
        &args(&["zero"], &["--move", "200 yd", "--units", "metric"]),
    );
    assert!(r.out.contains("dial up 0.47 mil"), "{}", r.out);
    assert!(r.out.contains("(1.6 moa)"), "{}", r.out);
}

#[test]
fn mpbr_keeps_the_bullet_in_the_zone() {
    let d = dir("mpbr", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let r = run(&d, &args(&["mpbr"], &["--vital", "8 in"]));
    assert!(r.ok, "{}", r.err);
    let zero_yd = number_after(&r.out, "zero at");
    let mpbr_yd = number_after(&r.out, "MPBR");
    assert!(r.out.contains("near limit     muzzle"), "{}", r.out);

    // Zeroed where it says, the bullet peaks 4 in up and is 4 in down at the MPBR.
    let mut s = truth();
    s.elevation_rad = s.zero_elevation(units::yards(zero_yd), 0.0).unwrap();
    let top = s.fly().unwrap().advance_to(Event::max_ordinate()).unwrap();
    let low = s.at_distance(units::yards(mpbr_yd)).unwrap();
    // The zero is rounded to 1 yd, which moves the peak by about 0.05 in.
    assert!((top.position_m.y - units::inches(4.0)).abs() < units::inches(0.1));
    assert!((low.position_m.y + units::inches(4.0)).abs() < units::inches(0.3));
    // Sighted in at 100 yd, the bullet is where the report says.
    let at_100 = number_after(&r.out, "at 100 yd");
    let there = s.at_distance(units::yards(100.0)).unwrap();
    assert!((there.position_m.y - units::inches(at_100)).abs() < units::inches(0.1));
    assert!(at_100 > 0.0 && at_100 <= 4.0, "{}", r.out);
}

/// The cells of a line of aligned output, split where two or more spaces
/// are: `["up", "4.42 mil", "±0.12", "15.2 moa"]`.
fn cells(line: &str) -> Vec<&str> {
    line.split("  ")
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect()
}

/// The rows of the `answers` section of `solve`'s output, as cells.
fn answers(out: &str) -> Vec<Vec<&str>> {
    let start = out
        .lines()
        .position(|l| l.trim() == "answers")
        .unwrap_or_else(|| panic!("no answers in\n{out}"));
    out.lines()
        .skip(start + 1)
        .take_while(|l| !l.trim().is_empty())
        .map(cells)
        .collect()
}

/// The answer to `label` given in `unit`: its value with the unit, and its ±.
fn answer<'a>(answers: &[Vec<&'a str>], label: &str, unit: &str) -> (&'a str, Option<&'a str>) {
    let row = answers
        .iter()
        .find(|r| r[0] == label && r[1].rsplit(' ').next() == Some(unit))
        .unwrap_or_else(|| panic!("no answer {label:?} in {unit} among {answers:?}"));
    (row[1], row.get(2).copied())
}

/// The row of a recipe's output whose first cell is `label`.
fn row<'a>(out: &'a str, label: &str) -> Vec<&'a str> {
    out.lines()
        .map(cells)
        .find(|c| c.first() == Some(&label))
        .unwrap_or_else(|| panic!("no row {label:?} in\n{out}"))
}

/// Asserts that a recipe's row shows the same value, unit and ± as the
/// `solve` answer it stands for.
fn same_as_answer(row: &[&str], answers: &[Vec<&str>], label: &str) {
    let unit = row[1].rsplit(' ').next().unwrap();
    let (value, sigma) = answer(answers, label, unit);
    assert_eq!(row[1], value, "{row:?} against {label:?}");
    assert_eq!(row.get(2).copied(), sigma, "{row:?} against {label:?}");
}

/// Asserts that `shown` (such as "0.04 in") is `answered` (such as "0.0 in")
/// to the precision of `answered`.
fn same_to_precision(shown: &str, answered: &str) {
    let (a, unit) = shown.split_once(' ').unwrap();
    let (b, unit_b) = answered.split_once(' ').unwrap();
    assert_eq!(unit, unit_b, "{shown:?} against {answered:?}");
    let places = b.split_once('.').map_or(0, |(_, f)| f.len());
    let half_step = 0.5 * 10f64.powi(-(places as i32));
    let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
    assert!(
        (a - b).abs() <= half_step + 1e-9,
        "{shown:?} against {answered:?}"
    );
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

/// The fit's status line, such as "3 facts, 3 unknowns, χ² 0.00".
fn status_line(out: &str) -> &str {
    out.lines()
        .find(|l| l.contains(" unknown"))
        .unwrap_or_else(|| panic!("no status line in\n{out}"))
}

/// Asserts that what a recipe says it changed, and its status line, are what
/// `solve` says for the explained command.
fn same_changes_and_status(recipe: &str, solved: &str) {
    for line in recipe.lines() {
        if ["dropped ", "freed ", "overridden "]
            .iter()
            .any(|p| line.starts_with(p))
        {
            assert!(solved.contains(line), "{line:?} not in\n{solved}");
        }
    }
    assert_eq!(status_line(recipe), status_line(solved));
}

/// Checks the near zero, far zero and highest point rows that `zero` and
/// `events` share against the answers to the crossing questions.
/// The same, for questions asked of a shot: `shot` is its prefix, such as
/// "moved: ", or empty for the first shot.
fn same_crossings(section: &str, a: &[Vec<&str>], shot: &str) {
    let near = row(section, "near zero");
    let near_label = format!("{shot}distance at the near zero");
    if near.get(2) == Some(&"may not exist; see below") {
        // Shown without its ±, which is meaningless here; see the note.
        let unit = near[1].rsplit(' ').next().unwrap();
        assert_eq!(near[1], answer(a, &near_label, unit).0);
    } else {
        same_as_answer(&near, a, &near_label);
    }
    let far = format!("{shot}distance at the far zero");
    same_as_answer(&row(section, "far zero"), a, &far);
    let top = row(section, "highest point");
    same_as_answer(&top, a, &format!("{shot}distance at the highest point"));
    let height = top[3].trim_end_matches(" above the line of sight");
    let unit = height.rsplit(' ').next().unwrap();
    let label = format!("{shot}height at the highest point");
    same_to_precision(height, answer(a, &label, unit).0);
}

/// Every number a recipe prints is the answer `solve` gives to the question
/// it asked, in the same unit and with the same ±, so that the command
/// `--explain` prints is a faithful starting point. The recipes label their
/// rows in their own words, so each is matched to its question here.
#[test]
fn every_recipe_agrees_with_its_explained_solve() {
    let d = dir("explain", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    // The angle unit each shows first, and the one beside it.
    for (system, angle, other) in [
        (&[][..], "moa", "mil"),
        (&["--units", "metric"][..], "mil", "moa"),
        (&["--angle", "mil"][..], "mil", "moa"),
    ] {
        // dope: one block per distance, with up/down and right/left signs.
        for zero in ["100 yd", "300 yd"] {
            let tail = [&["--at", "650 yd", "--at", "150 yd"], system].concat();
            let all = zeroed_args(&["dope"], zero, &tail);
            let (out, solved) = recipe_and_explained(&d, &strs(&all));
            let [solved] = &solved[..] else {
                panic!("{solved:?}")
            };
            same_changes_and_status(&out, solved);
            let a = answers(solved);
            for (i, at) in ["650 yd", "150 yd"].iter().enumerate() {
                let block = out.split(&format!("\n{at}\n")).nth(1).unwrap();
                let block = block.split("\n\n").next().unwrap();
                let lines: Vec<Vec<&str>> = block.lines().map(cells).collect();
                assert_eq!(lines.len(), 6, "{block}");
                for (rows, measure, ways) in [
                    (&lines[0], "elevation", ["up", "down"]),
                    (&lines[1], "windage", ["right", "left"]),
                ] {
                    let label = format!("{measure} at {at}");
                    let (first, sigma) = answer(&a, &label, angle);
                    let negative = first.starts_with('-');
                    assert_eq!(rows[0], ways[usize::from(negative)], "{rows:?} {first}");
                    assert_eq!(rows[1], first.trim_start_matches('-'), "{rows:?}");
                    assert_eq!(rows.get(2).copied(), sigma, "{rows:?}");
                    let second = answer(&a, &label, other).0;
                    assert_eq!(rows[3], second.trim_start_matches('-'), "{rows:?}");
                    if i == 1 && zero == "300 yd" && measure == "elevation" {
                        assert_eq!(rows[0], "down", "a far zero means dialling down near");
                    }
                }
                for r in &lines[2..] {
                    same_as_answer(r, &a, &format!("{} at {at}", r[0]));
                }
            }
        }

        // zero: the current zero, and the moved one as a second shot.
        let tail = [&["--move", "200 yd"], system].concat();
        let (out, solved) = recipe_and_explained(&d, &args(&["zero"], &tail));
        let [first] = &solved[..] else {
            panic!("{solved:?}")
        };
        same_changes_and_status(&out, first);
        let (now, moved) = out.split_once("\nMoved to ").unwrap();
        let a = answers(first);
        same_crossings(now, &a, "");
        let dial = moved.lines().next().unwrap();
        let dial = dial.split_once(": dial ").unwrap().1;
        let words: Vec<&str> = dial.split_whitespace().collect();
        let (dialled, sigma) = answer(&a, "elevation at 200 yd", angle);
        assert_eq!(
            words[0],
            if dialled.starts_with('-') {
                "down"
            } else {
                "up"
            }
        );
        assert_eq!(
            format!("{} {}", words[1], words[2]),
            dialled.trim_start_matches('-')
        );
        assert_eq!(Some(words[3]), sigma);
        let beside = answer(&a, "elevation at 200 yd", other).0;
        assert_eq!(format!("{} {}", words[4], words[5]), format!("({beside})"));
        same_crossings(moved, &a, "moved: ");

        // mpbr: with the muzzle inside the zone, and with it below.
        for (vital, half) in [("8 in", "4 in"), ("3 in", "1.5 in"), ("20 cm", "10 cm")] {
            let tail = [&["--vital", vital], system].concat();
            let (out, solved) = recipe_and_explained(&d, &args(&["mpbr"], &tail));
            let [solved] = &solved[..] else {
                panic!("{solved:?}")
            };
            same_changes_and_status(&out, solved);
            let a = answers(solved);
            same_as_answer(&row(&out, "zero at"), &a, "mpbr: distance at the far zero");
            same_as_answer(
                &row(&out, "near zero"),
                &a,
                "mpbr: distance at the near zero",
            );
            same_as_answer(
                &row(&out, "highest point"),
                &a,
                "mpbr: distance at the highest point",
            );
            let near = row(&out, "near limit");
            if near[1] == "muzzle" {
                assert_eq!(a.len(), 5, "{a:?}");
            } else {
                same_as_answer(&near, &a, &format!("mpbr: distance at rising to -{half}"));
            }
            // The range to sight in at follows --units.
            let sight_in = if system.contains(&"metric") {
                "100 m"
            } else {
                "100 yd"
            };
            same_as_answer(
                &row(&out, &format!("at {sight_in}")),
                &a,
                &format!("mpbr: height at {sight_in}"),
            );
            same_as_answer(
                &row(&out, "MPBR"),
                &a,
                &format!("mpbr: distance at falling to -{half}"),
            );
        }

        // events: the crossings, then transonic and subsonic with their times.
        let (out, solved) = recipe_and_explained(&d, &args(&["events"], system));
        let [solved] = &solved[..] else {
            panic!("{solved:?}")
        };
        same_changes_and_status(&out, solved);
        let a = answers(solved);
        same_crossings(&out, &a, "");
        for (label, mach) in [
            ("transonic (mach 1.2)", "mach 1.2"),
            ("subsonic (mach 1.0)", "mach 1"),
        ] {
            let r = row(&out, label);
            same_as_answer(&r, &a, &format!("distance at {mach}"));
            let time = r[3].trim_start_matches("after ");
            assert_eq!(time, answer(&a, &format!("time at {mach}"), "s").0, "{r:?}");
        }

        // fit: solve's own report, with the fitted value repeated after it.
        for (what, name, seen) in [
            ("velocity", "muzzle velocity", "velocity 2600 fps at 100 yd"),
            ("bc", "BC", "elevation 4.5 mil at 650 yd"),
        ] {
            let tail = [&["--observe", seen], system].concat();
            let (out, solved) = recipe_and_explained(&d, &args(&["fit", what], &tail));
            let [solved] = &solved[..] else {
                panic!("{solved:?}")
            };
            let fitted = out
                .strip_prefix(solved.as_str())
                .unwrap_or_else(|| panic!("fit {what}:\n{out}\nis not\n{solved}"));
            let fitted = fitted.trim().strip_prefix("fitted ").unwrap().trim();
            let rest = fitted.strip_prefix(name).unwrap().lines().next().unwrap();
            let estimate = row(solved, name);
            assert_eq!(cells(rest), &estimate[1..3], "{fitted}");
        }
    }
}

#[test]
fn dope_matches_the_core_library() {
    let d = dir("dope", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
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
        for (yards, block) in [(650.0, "650 yd"), (1000.0, "1000 yd")] {
            let at = &r.out[r.out.find(&format!("\n{block}\n")).unwrap() + 1..];
            let up = number_after(at, "up");
            let want = drop_mil(&t, yards) * scale;
            assert!((up - want).abs() < tolerance, "{up} at {yards}\n{}", r.out);
            let line = at
                .lines()
                .find(|l| l.trim_start().starts_with("up"))
                .unwrap();
            assert!(line.contains(&format!(" {unit} ")), "{line}");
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
    let d = dir("event", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let seen = format!("distance {:.3} m +- 5 m at subsonic", subsonic);
    let r = run(&d, &args(&["fit", "bc"], &["--observe", &seen]));
    assert!(r.ok, "{}", r.err);
    let bc = number_after(&r.out, "fitted       BC");
    assert!((bc - 0.315).abs() < 0.002, "{}", r.out);

    let r = run(
        &d,
        &args(&["solve"], &["--observe", "distance 900 yd at 900 yd"]),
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
    let d = dir("drop", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let r = run(&d, &args(&["check"], &["--drop", "load.bc"]));
    assert!(
        r.out
            .contains("dropped     load.bc (was load.bc = \"0.315\""),
        "{}",
        r.out
    );
    // Without the zero, nothing fixes the aim.
    let bare = ["rifle.toml", "load.toml", "@level", "@calm", "@icao"];
    let r = run(&d, &[&["check"][..], &bare].concat());
    assert!(
        r.out.contains("Free         2") && fixes(&r.out, "elevation", "observe a zero, or drops"),
        "{}",
        r.out
    );
    // Below the line of sight all the way, there are no crossings.
    let tail = [
        "--set",
        "rifle.elevation=0.5 mil+-0",
        "--set",
        "rifle.azimuth=0mil+-0",
    ];
    let r = run(&d, &[&["events"][..], &bare, &tail].concat());
    assert!(r.ok, "{}", r.err);
    assert!(
        r.out.contains("never rises above the line of sight"),
        "{}",
        r.out
    );
}

#[test]
fn std_is_the_three_presets() {
    let d = dir("std", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let three = run(&d, &args(&["table"], &["--csv"]));
    let one = run(
        &d,
        &[
            "table",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "@std",
            "--csv",
        ],
    );
    assert!(three.ok && one.ok, "{}{}", three.err, one.err);
    assert_eq!(three.out, one.out);
    let r = run(
        &d,
        &[
            "check",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "@std",
            "@icao",
        ],
    );
    assert!(!r.ok && r.err.contains("(@std)"), "{}", r.err);
}

#[test]
fn check_reports_a_missing_drag_model() {
    let d = dir("nodrag", &[("rifle.toml", RIFLE)]);
    let r = run(&d, &["check", "rifle.toml", "zero.toml", "@std"]);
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
            "rifle.toml",
            "zero.toml",
            "@std",
            "--set",
            "load.velocity=2710 fps",
            "--set",
            "load.bc=0.3",
            "--set",
            "load.mass=140gr",
        ],
    );
    assert!(
        r.out.contains("Free         0, once load.drag is given"),
        "{}",
        r.out
    );
    let r = run(&d, &["solve", "rifle.toml", "@std"]);
    assert!(
        !r.ok && r.err.contains("load.drag is not given"),
        "{}",
        r.err
    );
}

#[test]
fn std_is_suggested_when_all_three_are_missing() {
    let d = dir("suggest", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let r = run(
        &d,
        &[
            "mpbr",
            "rifle.toml",
            "load.toml",
            "zero.toml",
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
        &["check", "rifle.toml", "load.toml", "zero.toml", "@level"],
    );
    assert!(
        r.out.contains("use @calm") && !r.out.contains("@std"),
        "{}",
        r.out
    );
}

#[test]
fn values_need_no_space_before_the_unit() {
    let d = dir("spaces", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let table = |range: &[&str]| {
        let r = run(
            &d,
            &[
                &[
                    "table",
                    "rifle.toml",
                    "load.toml",
                    "zero.toml",
                    "@std",
                    "--csv",
                ][..],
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
    assert_eq!(tight.lines().count(), 4, "{tight}");
    // Without --step, a tenth of the range.
    assert_eq!(table(&["--range", "100yd..200yd"]).lines().count(), 12);
    let r = run(
        &d,
        &[
            "table",
            "rifle.toml",
            "load.toml",
            "zero.toml",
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
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "@std",
            "--at",
            "650yd",
        ],
    );
    assert!(r.ok && r.out.contains("\n650 yd\n"), "{}{}", r.out, r.err);
    let r = run(
        &d,
        &[
            "solve",
            "rifle.toml",
            "load.toml",
            "zero.toml",
            "@std",
            "--free",
            "load.velocity",
            "--observe",
            "velocity 2600fps+-10fps at 100yd",
        ],
    );
    assert!(r.ok, "{}", r.err);
}

#[test]
fn places_are_described_in_the_units_written() {
    let d = dir("written", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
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
        "elevation at 600 m",
        "velocity at 250 ms",
        "time at falling to -0.5 m",
    ] {
        assert!(r.out.contains(label), "{label} in\n{}", r.out);
    }
}
