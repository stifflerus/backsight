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

const RIFLE: &str = "[rifle]\nsight_height = \"1.9 in\"\nzero = \"100 yd\"\n";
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
            "@level",
            "@calm",
            "@icao",
            "--csv",
            "--range",
            "200..1000 yd step 400",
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
    let args = ["rifle.toml", "load.toml", "day.toml", "@level", "@calm"];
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
        r.out.starts_with("freed") && r.out.contains("Overdetermined"),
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
    assert!(r.out.contains("look angle \"0 deg\" (@level)"));
    assert!(r.out.contains("sight height \"1.9 in\" (rifle.toml:2)"));

    let r = run(&d, &["check", "rifle.toml", "load.toml", "@level", "@icao"]);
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
            .contains("Free         1 (one combination, involving muzzle velocity, BC"),
        "{}",
        r.out
    );
    let r = run(
        &d,
        &[
            &["solve"][..],
            &args,
            &["--free", "load.bc", "--free", "load.velocity"],
        ]
        .concat(),
    );
    assert!(
        !r.ok && r.err.contains("1 free, but this command needs 0"),
        "{}",
        r.err
    );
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
    let r = run(&d, &["check", "rifle.toml", "load.toml", "w.toml", "@icao"]);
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
        &["check", "rifle.toml", "load.toml", "w.toml", "sea.toml"],
    );
    assert!(r.err.contains("given two ways"), "{}", r.err);
}

#[test]
fn set_replaces_and_free_removes() {
    let d = dir("overrides", &[("rifle.toml", RIFLE), ("load.toml", LOAD)]);
    let base = ["rifle.toml", "load.toml", "@level", "@calm", "@icao"];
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
    assert!(
        r.out.contains("Unknown      BC, elevation, azimuth"),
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
        &[&["check"][..], &base, &["--free", "load.mass"]].concat(),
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
    let args = ["rifle.toml", "load.toml", "wind.toml", "@level", "@icao"];
    let csv = |extra: &[&str]| {
        let r = run(
            &d,
            &[
                &["table"][..],
                &args,
                extra,
                &["--csv", "--range", "500..500 yd step 100"],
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
fn a_misread_observation_is_inconsistent() {
    let t = truth();
    let mut day = String::new();
    for (yards, extra) in [(300.0, 0.0), (500.0, 0.0), (700.0, 2.0), (900.0, 0.0)] {
        day += &format!(
            "[[observe]]\nat = \"{yards} yd\"\nelevation = \"{:.6} mil +- 0.05\"\n",
            drop_mil(&t, yards) + extra
        );
    }
    let d = dir(
        "inconsistent",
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
            "day.toml",
            "@level",
            "@calm",
            "@icao",
            "--free",
            "load.bc",
        ],
    );
    assert!(r.ok, "{}", r.err);
    assert!(
        r.out.contains("Inconsistent") && r.out.contains("elevation at 700 yd (day.toml:"),
        "{}",
        r.out
    );
}
