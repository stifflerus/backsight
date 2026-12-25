// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks of the forward model against exact answers and finer steps.
use backsight_core::*;

const FLAT: &[(f32, f32)] = &[(0.0, 0.5)];

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} vs {b}");
}

fn rifle<R: Real>() -> Shot<'static, R> {
    let c = R::from_f64;
    let mut s = Shot::new(
        Drag::table(&G7, BallisticCoefficient::from_lb_in2(c(0.3))),
        c(823.0),
        Atmosphere::icao(c(0.0)).unwrap(),
    );
    s.sight_height_m = c(0.05);
    s
}

#[test]
fn vacuum_matches_parabola() {
    let mut s = Shot::new(Drag::None, 300.0, Atmosphere::icao(0.0).unwrap());
    s.elevation_rad = 0.5;
    let (vx, vy, g) = (300.0 * 0.5_f64.cos(), 300.0 * 0.5_f64.sin(), s.gravity_mps2);
    let mut f = s.fly().unwrap();
    let p = f.advance_to(Event::distance(1000.0)).unwrap();
    let t = 1000.0 / vx;
    close(p.time_s, t, 1e-9);
    close(p.position_m.y, vy * t - g * t * t / 2.0, 1e-8);
    let top = f.advance_to(Event::apex()).unwrap();
    close(top.time_s, vy / g, 1e-9);
    close(top.position_m.y, vy * vy / (2.0 * g), 1e-8);
    let end = f.advance_to(Event::far_zero()).unwrap();
    close(end.position_m.x, 2.0 * vx * vy / g, 1e-6);
}

#[test]
fn constant_drag_matches_exact_solution() {
    // Without gravity, v = v0 exp(-k x), and a crosswind drifts the projectile
    // by w (t - x / v0) in the frame moving with the air.
    let table = DragTable::new(FLAT).unwrap();
    let air = Atmosphere::from_density(1.2, 340.0).unwrap();
    let mut s = Shot::new(
        Drag::table(&table, BallisticCoefficient::from_kg_m2(200.0)),
        800.0,
        air,
    );
    s.gravity_mps2 = 0.0;
    let k = 1.2 * core::f64::consts::PI / 8.0 * 0.5 / 200.0;
    let p = s.at_distance(1000.0).unwrap();
    close(p.speed_mps(), 800.0 * (-k * 1000.0).exp(), 1e-6);
    close(p.time_s, ((k * 1000.0).exp() - 1.0) / (k * 800.0), 1e-8);

    let wind = [WindSegment {
        until_m: 1e4,
        tail_mps: 0.0,
        up_mps: 0.0,
        right_mps: 5.0,
    }];
    s.wind = &wind;
    let p = s.at_distance(1000.0).unwrap();
    close(p.position_m.z, 5.0 * (p.time_s - 1000.0 / 800.0), 1e-6);
}

#[test]
fn step_and_precision_errors_meet_targets() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(100.0, 0.0).unwrap();
    let mut fine = s;
    fine.step_m = 0.02;
    let reference = fine.at_distance(1000.0).unwrap().position_m.y;
    let normal = s.at_distance(1000.0).unwrap().position_m.y;

    let mut single = rifle::<f32>();
    single.elevation_rad = single.zero_elevation(100.0, 0.0).unwrap();
    let single = single.at_distance(1000.0).unwrap().position_m.y as f64;
    // Metres at 1000 m are the same number as mil.
    println!(
        "f64 error {:.2e} mil, f32 error {:.2e} mil",
        normal - reference,
        single - reference
    );
    close(normal, reference, 0.01);
    close(single, reference, 0.05);
}

#[test]
fn zero_is_on_the_line_of_sight() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(200.0, 0.0).unwrap();
    close(s.at_distance(200.0).unwrap().position_m.y, 0.0, 1e-9);
    let mut f = s.fly().unwrap();
    let near = f.advance_to(Event::near_zero()).unwrap();
    let top = f.advance_to(Event::max_ordinate()).unwrap();
    let far = f.advance_to(Event::far_zero()).unwrap();
    assert!(near.position_m.x < top.position_m.x && top.position_m.x < 200.0);
    close(far.position_m.x, 200.0, 1e-5);
    let mach = f.advance_to(Event::mach_below(1.2)).unwrap();
    close(mach.mach, 1.2, 1e-6);
}

#[test]
fn rising_and_falling_to_a_height_bracket_the_top() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(200.0, 0.0).unwrap();
    let top = s.fly().unwrap().advance_to(Event::max_ordinate()).unwrap();
    let half = top.position_m.y * 0.5;
    let mut f = s.fly().unwrap();
    let up = f.advance_to(Event::rising_to(half)).unwrap();
    let down = f.advance_to(Event::falling_to(half)).unwrap();
    close(up.position_m.y, half, 1e-9);
    close(down.position_m.y, half, 1e-9);
    assert!(up.position_m.x < top.position_m.x && top.position_m.x < down.position_m.x);
    // Above the top is never reached.
    let mut f = s.fly().unwrap();
    assert_eq!(
        f.advance_to(Event::rising_to(top.position_m.y * 2.0)),
        Err(Error::NotReached)
    );
}

#[test]
fn wind_direction_and_segments() {
    let mut s = rifle::<f64>();
    let quarter = core::f64::consts::FRAC_PI_2;
    let whole = [WindSegment::blowing_from(1000.0, 5.0, quarter)];
    let split = [
        WindSegment::blowing_from(333.3, 5.0, quarter),
        WindSegment::blowing_from(1000.0, 5.0, quarter),
    ];
    let near = [
        WindSegment::blowing_from(333.3, 5.0, quarter),
        WindSegment::blowing_from(1000.0, 0.0, 0.0),
    ];
    let far = [
        WindSegment::blowing_from(333.3, 0.0, 0.0),
        WindSegment::blowing_from(1000.0, 5.0, quarter),
    ];
    let mut drift = |w| {
        s.wind = w;
        s.at_distance(1000.0).unwrap().position_m.z
    };
    let all = drift(&whole);
    assert!(all < 0.0, "wind from the right pushes left");
    close(drift(&split), all, 1e-5);
    close(drift(&near) + drift(&far), all, 1e-3);
}

#[test]
fn inclined_shots_hit_high() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(100.0, 0.0).unwrap();
    let level = s.at_distance(600.0).unwrap().position_m.y;
    for angle in [-0.5, 0.5] {
        s.look_angle_rad = angle;
        assert!(s.at_distance(600.0).unwrap().position_m.y > level);
    }
}

#[test]
fn atmosphere_values() {
    let a = Atmosphere::<f64>::icao(0.0).unwrap();
    close(a.density_kg_m3(), 1.225, 1e-4);
    close(a.sound_speed_mps(), 340.29, 0.01);
    let high = Atmosphere::<f64>::icao(2000.0).unwrap();
    close(high.density_kg_m3(), 1.0065, 2e-4); // published ICAO value
    let (density, sound) = a.at_height(2000.0);
    close(density, high.density_kg_m3(), 1e-4);
    close(sound, high.sound_speed_mps(), 1e-3);
    // The preset uses the published historical density, which is about 0.05 %
    // above what the modern gas constants give for the same conditions.
    let metro = Atmosphere::<f64>::army_standard_metro();
    let same = Atmosphere::from_station_pressure(99_991.8, 288.15, 0.78).unwrap();
    close(metro.density_kg_m3(), same.density_kg_m3(), 1e-3);
    close(metro.sound_speed_mps(), same.sound_speed_mps(), 0.2);
}

#[test]
fn banded_bc_with_equal_bands_changes_nothing() {
    let bc = BallisticCoefficient::from_lb_in2(0.3);
    let bands = [
        BcBand {
            min_speed_mps: 600.0,
            bc,
        },
        BcBand {
            min_speed_mps: 0.0,
            bc,
        },
    ];
    let mut s = rifle::<f64>();
    let one = s.at_distance(800.0).unwrap();
    s.drag = Drag::Banded(G7, &bands);
    assert_eq!(one, s.at_distance(800.0).unwrap());
}

#[test]
fn bad_input_is_an_error() {
    let mut s = rifle::<f64>();
    assert_eq!(
        s.zero_elevation(50_000.0, 0.0),
        Err(Error::NoSolution(Stopped::NotReached))
    );
    s.muzzle_velocity_mps = f64::NAN;
    assert_eq!(
        s.at_distance(100.0),
        Err(Error::InvalidInput("muzzle_velocity_mps"))
    );
    assert!(Atmosphere::from_station_pressure(29.92, 288.0, 0.5).is_err());
    assert!(DragTable::new(&[(1.0, 0.3), (0.5, 0.2)]).is_err());
}

#[test]
fn range_table_includes_both_ends() {
    let rows: Vec<_> = rifle::<f32>()
        .range_table(0.0, 1000.0, 100.0)
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(rows.len(), 11);
    assert!((rows[10].position_m.x - 1000.0).abs() < 1e-3);
}

#[test]
fn next_crossing_finds_every_crossing_in_order() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(200.0, 0.0).unwrap();
    let mut named = s.fly().unwrap();
    let near = named.advance_to(Event::near_zero()).unwrap();
    let far = named.advance_to(Event::far_zero()).unwrap();

    let mut f = s.fly().unwrap();
    let first = f.next_crossing(Measure::HeightM, 0.0).unwrap();
    let second = f.next_crossing(Measure::HeightM, 0.0).unwrap();
    assert_eq!(first.direction, Direction::Rising);
    assert_eq!(second.direction, Direction::Falling);
    assert_eq!(first.sample, near);
    assert_eq!(second.sample, far);
    // A level shot never comes back up through the line of sight.
    assert_eq!(
        f.next_crossing(Measure::HeightM, 0.0),
        Err(Error::NotReached)
    );

    // The Mach number crosses 1.2 once, falling: the same as slowing below it.
    let mut f = s.fly().unwrap();
    let mach = f.next_crossing(Measure::Mach, 1.2).unwrap();
    assert_eq!(mach.direction, Direction::Falling);
    assert_eq!(
        mach.sample,
        s.fly().unwrap().advance_to(Event::mach_below(1.2)).unwrap()
    );

    // Starting on the value is not a crossing: the windage starts at zero.
    let mut f = s.fly().unwrap();
    assert_eq!(
        f.next_crossing(Measure::WindageM, 0.0),
        Err(Error::NotReached)
    );
}

#[test]
fn every_measure_can_be_crossed() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(200.0, 0.0).unwrap();
    s.wind = &[WindSegment {
        until_m: 1e9,
        tail_mps: 0.0,
        up_mps: 0.0,
        right_mps: 3.0,
    }];
    let at_600 = s.at_distance(600.0).unwrap();
    let cases = [
        (Measure::DistanceM, at_600.position_m.x),
        (Measure::TimeS, at_600.time_s),
        (Measure::SpeedMps, at_600.speed_mps()),
        (Measure::Mach, at_600.mach),
        (Measure::WindageM, at_600.position_m.z),
        (
            Measure::WindageCorrectionRad,
            at_600.windage_correction_rad().unwrap(),
        ),
    ];
    for (measure, value) in cases {
        let crossed = s.fly().unwrap().next_crossing(measure, value).unwrap();
        close(crossed.sample.position_m.x, 600.0, 1e-3);
    }
    // The elevation to dial falls from far above at the muzzle, so it
    // passes a large value twice: just past the muzzle, and far out.
    let mut f = s.fly().unwrap();
    let up = at_600.elevation_correction_rad().unwrap();
    let near = f
        .next_crossing(Measure::ElevationCorrectionRad, up)
        .unwrap();
    let far = f
        .next_crossing(Measure::ElevationCorrectionRad, up)
        .unwrap();
    assert_eq!(near.direction, Direction::Falling);
    assert!(near.sample.position_m.x < 10.0);
    close(far.sample.position_m.x, 600.0, 1e-3);
    // A flight cannot work out an energy, which needs a mass.
    assert_eq!(
        s.fly().unwrap().next_crossing(Measure::EnergyJ, 1000.0),
        Err(Error::InvalidInput("mass_kg"))
    );
}

#[test]
fn extent_covers_the_whole_flight() {
    let mut s = rifle::<f64>();
    s.elevation_rad = s.zero_elevation(200.0, 0.0).unwrap();
    let e = s.fly().unwrap().extent(Measure::SpeedMps).unwrap();
    close(e.first, 823.0, 1e-9);
    assert!(e.max >= e.first && e.min <= e.last && e.min > 0.0);
    close(e.end_time_s, s.max_time_s, 0.06);
    let h = s.fly().unwrap().extent(Measure::HeightM).unwrap();
    close(h.first, -0.05, 1e-12);
    assert!(h.max > 0.0 && h.last < -100.0);
}

#[test]
fn every_place_is_a_crossing_or_a_highest_point() {
    let mut s = rifle::<f64>();
    s.elevation_rad = 0.002;
    // A distance is where the distance measure rises through it.
    assert_eq!(
        Event::distance(300.0),
        Event::Crossing(Measure::DistanceM, 300.0, Direction::Rising)
    );
    let a = s.fly().unwrap().advance_to(Event::distance(300.0)).unwrap();
    let b = s
        .fly()
        .unwrap()
        .advance_to(Event::Crossing(
            Measure::DistanceM,
            300.0,
            Direction::Rising,
        ))
        .unwrap();
    assert_eq!(a, b);
    // With a direction, being there counts: the muzzle is at 0 m and 0 s.
    let muzzle = s.fly().unwrap().advance_to(Event::distance(0.0)).unwrap();
    assert_eq!(muzzle.time_s, 0.0);
    assert_eq!(
        s.fly().unwrap().advance_to(Event::time(0.0)).unwrap(),
        muzzle
    );
    // The highest point of the height is the max ordinate; a level shot's
    // apex is the same place.
    let top = s.fly().unwrap().advance_to(Event::max_ordinate()).unwrap();
    let apex = s.fly().unwrap().advance_to(Event::apex()).unwrap();
    close(top.position_m.x, apex.position_m.x, 1e-9);
    close(top.rise_m, top.position_m.y, 1e-12);
    // Only positions have a highest point.
    assert!(matches!(
        s.fly()
            .unwrap()
            .advance_to(Event::Highest(Measure::SpeedMps)),
        Err(Error::InvalidInput(_))
    ));
}
