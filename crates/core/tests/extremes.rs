// SPDX-License-Identifier: GPL-3.0-or-later
//! Extreme and pathological cases of the forward model and the solver: steep
//! look angles, odd zeros, events that are never reached, and very tight or
//! conflicting data.
use backsight_core::*;

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} vs {b}");
}

/// A 6.5 mm 140 gr match load: G7 0.315, 2710 fps, 1.9 in sight, ICAO air.
fn load() -> Shot<'static, f64> {
    let mut s = Shot::new(
        Drag::table(&G7, BallisticCoefficient::from_lb_in2(0.315)),
        units::feet_per_second(2710.0),
        Atmosphere::icao(0.0).unwrap(),
    );
    s.sight_height_m = units::inches(1.9);
    s
}

/// `load`, zeroed at 100 yd on a level shot.
fn zeroed() -> Shot<'static, f64> {
    let mut s = load();
    s.elevation_rad = s.zero_elevation(units::yards(100.0), 0.0).unwrap();
    s
}

/// Solves for elevation alone, from a zero at `distance`.
fn zero_by_solver(shot: Shot<'static, f64>, distance: f64) -> f64 {
    let obs = [Observation::zero(distance)];
    let unknowns = [Unknown::new(Quantity::ElevationRad)];
    let mut p = Problem::new(shot);
    p.observations = &obs;
    p.unknowns = &unknowns;
    p.solve().unwrap().estimates()[0].value
}

fn event_at(s: &Shot<f64>, event: Event<f64>) -> Result<Sample<f64>, Error> {
    s.fly().unwrap().advance_to(event)
}

#[test]
fn gravity_slows_an_uphill_shot_and_speeds_a_downhill_one() {
    // In a vacuum, energy is conserved: v² = v0² - 2 g h, where h is the true
    // height gained, whatever the look angle.
    let mut s = load();
    s.drag = Drag::None;
    let v0 = s.muzzle_velocity_mps;
    let mut speeds = [0.0; 3];
    for (i, degrees) in [-60.0_f64, 0.0, 60.0].into_iter().enumerate() {
        s.look_angle_rad = degrees.to_radians();
        let p = s.at_distance(units::yards(1000.0)).unwrap();
        let (sin, cos) = s.look_angle_rad.sin_cos();
        let height = p.position_m.x * sin + p.position_m.y * cos;
        close(
            p.speed_mps(),
            (v0 * v0 - 2.0 * s.gravity_mps2 * height).sqrt(),
            1e-3,
        );
        speeds[i] = p.speed_mps();
    }
    assert!(speeds[0] > speeds[1] && speeds[1] > speeds[2], "{speeds:?}");
}

#[test]
fn thinner_air_uphill_outweighs_gravity_for_a_steep_long_shot() {
    // At 80° up, the bullet climbs about 900 m in 1000 yd, where the air is
    // about 9 % thinner. Less drag gains it more than gravity costs it; going
    // down, the denser air costs more than gravity gives.
    let speed = |degrees: f64| {
        let mut s = zeroed();
        s.look_angle_rad = degrees.to_radians();
        s.at_distance(units::yards(1000.0)).unwrap().speed_mps()
    };
    let (down, level, up) = (speed(-80.0), speed(0.0), speed(80.0));
    assert!(up > level && level > down, "{down} {level} {up}");
}

#[test]
fn a_vertical_shot_needs_only_enough_elevation_for_the_sight_height() {
    // Straight up or down, gravity pulls along the line of sight, so nothing
    // drops across it: the bore only has to cross the sight height.
    let d = units::yards(100.0);
    for degrees in [90.0_f64, -90.0] {
        let mut s = load();
        s.look_angle_rad = degrees.to_radians();
        let sol = zero_by_solver(s, d);
        close(sol, (s.sight_height_m / d).atan(), 1e-6);
    }
}

#[test]
fn steep_angles_still_give_two_crossings() {
    for degrees in [-89.0_f64, 89.0] {
        let mut s = load();
        s.look_angle_rad = degrees.to_radians();
        let sol = zero_by_solver(s, units::yards(100.0));
        s.elevation_rad = sol;
        let near = event_at(&s, Event::near_zero()).unwrap();
        let far = event_at(&s, Event::far_zero()).unwrap();
        close(near.position_m.x, units::yards(100.0), 1e-3);
        assert!(
            far.position_m.x > units::yards(1500.0),
            "{}",
            far.position_m.x
        );
    }
}

#[test]
fn a_zero_one_inch_away_needs_a_steep_bore_and_is_weak() {
    // To rise 1.9 in over 1 in, the bore points about 62° above the sight.
    let sol = zero_by_solver(load(), units::inches(1.0));
    close(sol, (1.9_f64).atan(), 1e-3);
}

#[test]
fn a_very_long_zero_lobs_the_bullet() {
    // 5000 yd is reachable, but only with about 270 mil of elevation; the
    // highest point is near 3000 yd.
    let d = units::yards(5000.0);
    let mut s = load();
    let sol = zero_by_solver(s, d);
    s.elevation_rad = sol;
    let mil = units::to_mil(s.elevation_rad);
    assert!((250.0..300.0).contains(&mil), "{mil}");
    close(
        event_at(&s, Event::far_zero()).unwrap().position_m.x,
        d,
        1e-3,
    );
    let top = event_at(&s, Event::max_ordinate()).unwrap().position_m.x;
    assert!((units::yards(2800.0)..units::yards(3200.0)).contains(&top));
}

#[test]
fn zeros_out_of_reach_are_errors() {
    let s = load();
    assert_eq!(
        s.zero_elevation(units::yards(100_000.0), 0.0),
        Err(Error::NoSolution(Stopped::NotReached))
    );
    let mut slow = load();
    slow.muzzle_velocity_mps = units::feet_per_second(50.0);
    assert!(slow.zero_elevation(units::yards(100.0), 0.0).is_err());
    let obs = [Observation::zero(units::yards(100.0))];
    let unknowns = [Unknown::new(Quantity::ElevationRad)];
    let mut p = Problem::new(slow);
    p.observations = &obs;
    p.unknowns = &unknowns;
    assert!(p.solve().is_err());
}

#[test]
fn a_negative_zero_distance_is_behind_the_muzzle() {
    let mut s = load();
    assert!(matches!(
        s.zero_elevation(units::yards(-100.0), 0.0),
        Err(Error::InvalidInput(_))
    ));
    // A time before the shot is a place like any other, one never reached.
    s.elevation_rad = 0.001;
    assert!(matches!(
        event_at(&s, Event::time(-1.0)),
        Err(Error::NotReached)
    ));
}

#[test]
fn a_sight_below_the_bore_crosses_once() {
    // The bullet starts above the line of sight, so it can only come down
    // through it.
    let mut s = load();
    s.sight_height_m = units::inches(-2.0);
    s.elevation_rad = s.zero_elevation(units::yards(100.0), 0.0).unwrap();
    close(
        event_at(&s, Event::far_zero()).unwrap().position_m.x,
        units::yards(100.0),
        1e-3,
    );
    assert_eq!(event_at(&s, Event::near_zero()), Err(Error::NotReached));
}

#[test]
fn a_sight_on_the_bore_line_starts_on_the_line_of_sight() {
    let mut s = load();
    s.sight_height_m = 0.0;
    s.elevation_rad = s.zero_elevation(units::yards(100.0), 0.0).unwrap();
    let top = event_at(&s, Event::max_ordinate()).unwrap();
    close(top.position_m.x, units::yards(50.0), units::yards(1.0));
    assert!(top.position_m.y > 0.0);
}

#[test]
fn mach_events_never_reached_or_reached_at_once() {
    let s = zeroed();
    let muzzle = s.at_distance(0.0).unwrap().mach;
    close(muzzle, 2.43, 0.01);
    // Slowing through mach 5 never happens: it starts slower.
    assert_eq!(event_at(&s, Event::mach_below(5.0)), Err(Error::NotReached));
    let just_below = event_at(&s, Event::mach_below(muzzle - 0.03)).unwrap();
    assert!(just_below.position_m.x < units::yards(50.0));
    let transonic = event_at(&s, Event::mach_below(1.2)).unwrap();
    close(
        transonic.position_m.x,
        units::yards(1103.0),
        units::yards(5.0),
    );
}

#[test]
fn heights_above_the_top_or_below_the_muzzle_are_not_reached_rising() {
    let s = zeroed();
    let top = event_at(&s, Event::max_ordinate()).unwrap().position_m.y;
    assert_eq!(
        event_at(&s, Event::rising_to(top + 0.01)),
        Err(Error::NotReached)
    );
    assert_eq!(
        event_at(&s, Event::falling_to(top + 0.01)),
        Err(Error::NotReached)
    );
    assert_eq!(
        event_at(&s, Event::rising_to(-s.sight_height_m - 0.01)),
        Err(Error::NotReached)
    );
    // Falling a long way is fine: a kilometre below the line of sight.
    let deep = event_at(&s, Event::falling_to(-1000.0)).unwrap();
    assert!(deep.position_m.x > units::yards(4000.0));
}

#[test]
fn a_time_beyond_the_flight_limit_is_not_reached() {
    let s = zeroed();
    assert_eq!(event_at(&s, Event::time(1e6)), Err(Error::NotReached));
    let mut short = zeroed();
    short.max_time_s = 0.05;
    assert_eq!(
        short.at_distance(units::yards(1000.0)),
        Err(Error::NotReached)
    );
}

#[test]
fn out_of_range_inputs_are_named() {
    let bad = |f: &dyn Fn(&mut Shot<'static, f64>), name: &'static str| {
        let mut s = zeroed();
        f(&mut s);
        assert_eq!(
            s.at_distance(100.0),
            Err(Error::InvalidInput(name)),
            "{name}"
        );
    };
    bad(&|s| s.muzzle_velocity_mps = 0.0, "muzzle_velocity_mps");
    bad(&|s| s.muzzle_velocity_mps = -800.0, "muzzle_velocity_mps");
    bad(&|s| s.muzzle_velocity_mps = 6000.0, "muzzle_velocity_mps");
    bad(&|s| s.look_angle_rad = 7.0, "look_angle_rad");
    bad(&|s| s.step_m = 0.0, "step_m");
    bad(&|s| s.step_m = -1.0, "step_m");
    bad(&|s| s.max_time_s = 0.0, "max_time_s");
    bad(&|s| s.sight_height_m = 3.0, "sight_height_m");
    for bc in [0.0, -0.3] {
        let mut s = zeroed();
        s.drag = Drag::table(&G7, BallisticCoefficient::from_lb_in2(bc));
        assert!(matches!(s.at_distance(100.0), Err(Error::InvalidInput(_))));
    }
    assert!(Atmosphere::from_station_pressure(101_325.0, 0.0, 0.5).is_err());
    assert!(Atmosphere::from_station_pressure(101_325.0, 288.15, 1.5).is_err());
    assert!(Atmosphere::from_station_pressure(101_325.0, 288.15, -0.1).is_err());
    assert!(Atmosphere::from_station_pressure(0.0, 288.15, 0.5).is_err());
    assert!(Atmosphere::from_station_pressure(1.0, 288.15, 0.5).is_err());
    assert!(Weather::from_sea_level_pressure(101_325.0, 30_000.0, 288.15, 0.5).is_err());
    assert!(Weather::from_sea_level_pressure(101_325.0, -1000.0, 288.15, 0.5).is_ok());
}

#[test]
fn a_huge_bc_flies_nearly_without_drag() {
    let mut s = zeroed();
    s.drag = Drag::table(&G7, BallisticCoefficient::from_lb_in2(50.0));
    let p = s.at_distance(units::yards(1000.0)).unwrap();
    assert!(p.speed_mps() > 0.99 * s.muzzle_velocity_mps);
}

#[test]
fn a_tiny_bc_never_gets_far() {
    let mut s = zeroed();
    s.drag = Drag::table(&G7, BallisticCoefficient::from_lb_in2(0.001));
    assert_eq!(s.at_distance(units::yards(100.0)), Err(Error::NotReached));
}

#[test]
fn very_tight_data_gives_a_correspondingly_tight_answer() {
    let truth = zeroed();
    let v100 = truth.at_distance(units::yards(100.0)).unwrap().speed_mps();
    for sigma in [1.0, 0.01, 1e-4] {
        let obs = [
            Observation::zero(units::yards(100.0)),
            Observation::new(
                Event::distance(units::yards(100.0)),
                Measure::SpeedMps,
                v100,
            )
            .with_sigma(sigma),
        ];
        let unknowns = [
            Unknown::new(Quantity::ElevationRad),
            Unknown::new(Quantity::MuzzleVelocityMps),
        ];
        let mut s = zeroed();
        s.muzzle_velocity_mps = 800.0;
        let mut p = Problem::new(s);
        p.observations = &obs;
        p.unknowns = &unknowns;
        let sol = p.solve().unwrap();
        let v = &sol.estimates()[1];
        close(v.value, truth.muzzle_velocity_mps, 1e-6 + sigma);
        assert!(v.sigma < 1.5 * sigma, "{} for σ {sigma}", v.sigma);
    }
}

#[test]
fn the_same_observation_twice_shrinks_the_uncertainty_by_root_two() {
    let truth = zeroed();
    let v100 = truth.at_distance(units::yards(100.0)).unwrap().speed_mps();
    let speed = Observation::new(
        Event::distance(units::yards(100.0)),
        Measure::SpeedMps,
        v100,
    )
    .with_sigma(1.0);
    let sigma = |n: usize| {
        let obs = [Observation::zero(units::yards(100.0)), speed, speed];
        let unknowns = [
            Unknown::new(Quantity::ElevationRad),
            Unknown::new(Quantity::MuzzleVelocityMps),
        ];
        let mut p = Problem::new(zeroed());
        p.observations = &obs[..1 + n];
        p.unknowns = &unknowns;
        p.solve().unwrap().estimates()[1].sigma
    };
    close(sigma(1) / sigma(2), 2.0_f64.sqrt(), 0.01);
}

#[test]
fn conflicting_observations_at_one_place_have_no_solution() {
    let at = Event::distance(units::yards(100.0));
    let obs = [
        Observation::zero(units::yards(100.0)),
        Observation::new(at, Measure::SpeedMps, units::feet_per_second(2600.0)).with_sigma(0.3),
        Observation::new(at, Measure::SpeedMps, units::feet_per_second(2500.0)).with_sigma(0.3),
    ];
    let unknowns = [
        Unknown::new(Quantity::ElevationRad),
        Unknown::new(Quantity::MuzzleVelocityMps),
    ];
    let mut p = Problem::new(zeroed());
    p.observations = &obs;
    p.unknowns = &unknowns;
    let no_better = Error::NoSolution(Stopped::NoImprovement);
    assert_eq!(p.solve().err(), Some(no_better));
    let sol = p.closest().unwrap();
    // The fit splits the difference.
    let v = sol.predict(at, Measure::SpeedMps).unwrap().value;
    close(v, units::feet_per_second(2550.0), 0.5);
}

#[test]
fn more_observations_than_the_limit_are_refused() {
    let one = Observation::zero(units::yards(100.0));
    let obs = [one; problem::MAX_OBSERVATIONS + 1];
    let mut p = Problem::new(zeroed());
    p.observations = &obs;
    assert!(matches!(p.solve(), Err(Error::InvalidInput(_))));
    p.observations = &obs[..problem::MAX_OBSERVATIONS];
    assert!(p.solve().is_ok());
}

#[test]
fn predictions_past_the_end_are_not_reached() {
    let obs = [Observation::zero(units::yards(100.0))];
    let unknowns = [Unknown::new(Quantity::ElevationRad)];
    let mut p = Problem::new(load());
    p.observations = &obs;
    p.unknowns = &unknowns;
    let sol = p.solve().unwrap();
    for event in [
        Event::distance(1e9),
        Event::mach_below(0.01),
        Event::time(1e6),
    ] {
        assert_eq!(
            sol.predict(event, Measure::SpeedMps).err(),
            Some(Error::NotReached)
        );
    }
}

#[test]
fn tight_data_that_cannot_all_be_true_still_has_a_closest_fit() {
    // The same speed, to a thousandth of a foot per second, from 10 to 220 yd:
    // no bullet holds its speed like that, so no fit can come close.
    let mut obs = vec![Observation::zero(units::yards(100.0))];
    for i in 1..=22 {
        obs.push(
            Observation::new(
                Event::distance(units::yards(10.0 * i as f64)),
                Measure::SpeedMps,
                units::feet_per_second(2600.0),
            )
            .with_sigma(units::feet_per_second(0.001)),
        );
    }
    let unknowns = [
        Unknown::new(Quantity::ElevationRad),
        Unknown::new(Quantity::MuzzleVelocityMps),
    ];
    let mut p = Problem::new(zeroed());
    p.observations = &obs;
    p.unknowns = &unknowns;
    assert!(matches!(p.solve(), Err(Error::NoSolution(_))));
    let sol = p.closest().unwrap();
    // The worst misfit is an end of the run, by far more than MISSED_SIGMAS.
    let worst = sol.worst().unwrap();
    assert!(
        matches!(worst.constraint, Constraint::Observation(1 | 22)),
        "{:?}",
        worst.constraint
    );
    assert!(worst.normalized().abs() > 1e4, "{}", worst.normalized());
    // The fitted velocity matches the middle of the run, near 2600 fps there.
    let mid = sol
        .predict(Event::distance(units::yards(115.0)), Measure::SpeedMps)
        .unwrap()
        .value;
    close(
        mid,
        units::feet_per_second(2600.0),
        units::feet_per_second(5.0),
    );
}

/// Solves `unknowns` from `obs`, starting from `start`.
fn solve_from<'a>(
    start: Shot<'static, f64>,
    obs: &'a [Observation<f64>],
    unknowns: &'a [Unknown<f64>],
) -> Solution<'a, f64> {
    let mut p = Problem::new(start);
    p.observations = obs;
    p.unknowns = unknowns;
    p.solve().unwrap()
}

#[test]
fn a_two_thousand_yard_zero_is_determined_and_five_thousand_is_weak() {
    let obs = |yards: f64| {
        [Observation::zero(units::yards(yards)).with_sigma(units::inches(0.0036 * yards))]
    };
    let unknowns = [
        Unknown::new(Quantity::ElevationRad),
        Unknown::new(Quantity::MuzzleVelocityMps),
    ];
    // Elevation alone is determined at 2000 yd.
    let far = obs(2000.0);
    let sol = solve_from(load(), &far, &unknowns[..1]);
    assert_eq!(sol.status(), Status::Determined);
    let mil = units::to_mil(sol.estimates()[0].value);
    assert!((30.0..45.0).contains(&mil), "{mil}");
    // At 5000 yd, a 15 fps uncertainty in velocity makes elevation weak.
    let prior = [
        Observation::zero(units::yards(5000.0)).with_sigma(units::inches(18.0)),
        Observation::new(
            Event::distance(0.0),
            Measure::SpeedMps,
            load().muzzle_velocity_mps,
        )
        .with_sigma(units::feet_per_second(15.0)),
    ];
    let sol = solve_from(load(), &prior, &unknowns);
    assert_eq!(sol.status(), Status::WeaklyDetermined);
    assert!(sol.estimates()[0].weak);
}

#[test]
fn observations_at_the_muzzle_fix_sight_height_and_velocity() {
    let truth = load();
    let obs = [
        Observation::zero(units::yards(100.0)),
        Observation::new(
            Event::distance(0.0),
            Measure::HeightM,
            -truth.sight_height_m,
        ),
        Observation::new(
            Event::distance(0.0),
            Measure::SpeedMps,
            units::feet_per_second(2700.0),
        ),
    ];
    let unknowns = [
        Unknown::new(Quantity::ElevationRad),
        Unknown::new(Quantity::SightHeightM),
        Unknown::new(Quantity::MuzzleVelocityMps),
    ];
    let mut start = load();
    start.sight_height_m = 0.02;
    let sol = solve_from(start, &obs, &unknowns);
    close(sol.estimates()[1].value, truth.sight_height_m, 1e-9);
    close(
        sol.estimates()[2].value,
        units::feet_per_second(2700.0),
        1e-6,
    );
}

#[test]
fn bc_and_velocity_from_a_time_and_a_speed_downrange() {
    let truth = zeroed();
    let at = units::yards(700.0);
    let p = truth.at_distance(at).unwrap();
    let obs = [
        Observation::zero(units::yards(100.0)),
        Observation::new(Event::distance(at), Measure::TimeS, p.time_s),
        Observation::new(Event::distance(at), Measure::SpeedMps, p.speed_mps()),
    ];
    let unknowns = [
        Unknown::new(Quantity::ElevationRad),
        Unknown::new(Quantity::BallisticCoefficientKgM2),
        Unknown::new(Quantity::MuzzleVelocityMps),
    ];
    let mut start = zeroed();
    start.muzzle_velocity_mps = 800.0;
    start.drag = Drag::table(&G7, BallisticCoefficient::from_lb_in2(0.25));
    let sol = solve_from(start, &obs, &unknowns);
    assert_eq!(sol.status(), Status::Determined);
    close(
        sol.estimates()[1].value,
        BallisticCoefficient::from_lb_in2(0.315).kg_m2(),
        1e-3,
    );
    close(sol.estimates()[2].value, truth.muzzle_velocity_mps, 1e-4);
}

#[test]
fn temperature_from_a_long_range_drop() {
    // Hotter air is thinner: less drop at 1000 yd. One drop finds it.
    let hot = Weather::from_sea_level_pressure(101_325.0, 0.0, 308.15, 0.0).unwrap();
    let mut truth = zeroed();
    truth.atmosphere = hot.atmosphere().unwrap();
    let at = units::yards(1000.0);
    let drop = truth
        .at_distance(at)
        .unwrap()
        .elevation_correction_rad()
        .unwrap();
    let obs = [Observation::new(
        Event::distance(at),
        Measure::ElevationCorrectionRad,
        drop,
    )];
    let unknowns = [Unknown::new(Quantity::TemperatureK).with_guess(288.15)];
    let mut p = Problem::new(truth);
    p.weather = Some(Weather {
        temperature_k: 288.15,
        ..hot
    });
    p.observations = &obs;
    p.unknowns = &unknowns;
    let sol = p.solve().unwrap();
    close(sol.estimates()[0].value, 308.15, 1e-3);
}
