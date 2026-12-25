// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks of the constraint solver: the use cases in REQUIREMENTS.md §3,
//! status classification, failures, and uncertainty against Monte Carlo.
use backsight_core::*;

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} vs {b}");
}

fn rel(a: f64, b: f64, tolerance: f64) {
    assert!(((a - b) / b).abs() <= tolerance, "{a} vs {b}");
}

const BC: f64 = 0.300 * 703.069_58; // G7 0.300 lb/in², in kg/m²

/// The truth used to make synthetic data: zeroed at 100 yd.
fn truth<R: Real>() -> Shot<'static, R> {
    let c = R::from_f64;
    let mut s = Shot::new(
        Drag::table(&G7, BallisticCoefficient::from_kg_m2(c(BC))),
        c(823.0),
        Atmosphere::icao(c(0.0)).unwrap(),
    );
    s.sight_height_m = c(0.05);
    s.elevation_rad = s.zero_elevation(c(units::yards(100.0)), R::zero()).unwrap();
    s
}

fn drop_at(shot: &Shot<f64>, distance: f64) -> Fact<f64> {
    let at = Event::distance(distance);
    let value = shot
        .at_distance(distance)
        .unwrap()
        .elevation_correction_rad()
        .unwrap();
    Fact::measure(at, Measure::ElevationCorrectionRad, value)
}

fn zero<R: Real>(distance: R) -> Fact<R> {
    Fact::measure(Event::distance(distance), Measure::HeightM, R::zero())
}

/// `facts`, then every other input of `p` fixed at the shot's value, except
/// those in `unknown`.
fn fixing<R: Real>(p: &Problem<R>, unknown: &[Quantity], facts: &[Fact<R>]) -> Vec<Fact<R>> {
    let mut out = facts.to_vec();
    for q in Quantity::ALL {
        let told = facts.iter().any(|f| f.subject == Subject::Input(q));
        if !told
            && !unknown.contains(&q)
            && let Ok(v) = p.value(q)
        {
            out.push(Fact::exact(q, v));
        }
    }
    out
}

/// Whether the facts fix every unknown.
fn determined<R: Real>(sol: &Solution<R>) -> bool {
    sol.estimates().iter().all(|e| !e.is_free())
}

/// Whether the facts fix every unknown, with facts to spare.
fn overdetermined(sol: &Solution<f64>) -> bool {
    determined(sol) && sol.residuals().len() > sol.estimates().len()
}

fn estimate(sol: &Solution<f64>, q: Quantity) -> Estimate<f64> {
    *sol.estimate(q).unwrap()
}

fn index(p: &Problem<f64>, q: Quantity) -> usize {
    let (unknowns, n) = p.unknowns();
    unknowns[..n].iter().position(|u| u.quantity == q).unwrap()
}

/// A shot that starts from wrong values, for the solver to correct.
fn wrong() -> Shot<'static, f64> {
    let mut s = truth::<f64>();
    s.elevation_rad = 0.0;
    s.muzzle_velocity_mps = 780.0;
    s.drag = Drag::table(&G7, BallisticCoefficient::from_kg_m2(180.0));
    s
}

use Quantity::{
    BallisticCoefficientKgM2 as Bc, CrosswindMps, ElevationRad as Elevation,
    MuzzleVelocityMps as Velocity, StationPressurePa, TailwindMps, TemperatureK,
};

#[test]
fn u1_zeroing_matches_forward_model() {
    let mut s = truth::<f64>();
    let expected = s.elevation_rad;
    s.elevation_rad = 0.0;
    let mut p = Problem::new(s);
    let facts = fixing(&p, &[Elevation], &[zero(units::yards(100.0))]);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(determined(&sol));
    close(sol.estimates()[0].value, expected, 1e-10);
    // The zero's typical 0.1 mil σ becomes the elevation's.
    rel(sol.estimates()[0].sigma, 1e-4, 0.01);
    assert_eq!(sol.residuals()[0].fact, 0);
    // The solved shot is usable as is, and the prediction carries σ.
    let far = sol
        .shot()
        .unwrap()
        .at_distance(units::yards(1000.0))
        .unwrap();
    let pred = sol
        .predict(Event::distance(units::yards(1000.0)), Measure::HeightM)
        .unwrap();
    close(pred.value, far.position_m.y, 1e-9);
    rel(pred.sigma, 1e-4 * units::yards(1000.0), 0.02);
}

#[test]
fn an_exact_fact_about_an_input_fixes_it_and_a_missing_one_leaves_it_unknown() {
    let mut p = Problem::new(truth::<f64>());
    // No facts: every input of the problem is unknown.
    assert_eq!(p.unknowns().1, 8);
    let facts = [Fact::exact(Velocity, 800.0), Fact::input(Bc, BC, 0.1 * BC)];
    p.facts = &facts;
    let (unknowns, n) = p.unknowns();
    assert_eq!(n, 7);
    let has = |q| unknowns[..n].iter().any(|u| u.quantity == q);
    assert!(!has(Velocity) && has(Bc));
    // A second exact fact about the same input is weighed like any other.
    let facts = fixing(
        &p,
        &[Elevation],
        &[
            Fact::exact(Velocity, 823.0),
            zero(91.44),
            Fact::exact(Velocity, 830.0),
        ],
    );
    p.facts = &facts;
    let closest = p.closest().unwrap();
    assert_eq!(closest.stopped(), Some(Stopped::NoImprovement));
    assert_eq!(closest.worst().unwrap().fact, 2);
    // A negative or infinite σ is refused.
    let bad = [Fact::input(Velocity, 823.0, -1.0)];
    p.facts = &bad;
    assert!(matches!(p.solve(), Err(Error::InvalidInput(_))));
}

#[test]
fn u2_u3_recover_bc_and_muzzle_velocity() {
    let t = truth::<f64>();
    let mut obs = vec![zero(units::yards(100.0))];
    for y in [300.0, 600.0, 800.0, 1000.0] {
        obs.push(drop_at(&t, units::yards(y)));
    }
    // U2: BC.
    let mut s = wrong();
    s.muzzle_velocity_mps = 823.0;
    let mut p = Problem::new(s);
    let facts = fixing(&p, &[Elevation, Bc], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(overdetermined(&sol));
    rel(estimate(&sol, Bc).value, BC, 1e-6); // Q3 asks for 0.1 %
    // U3: muzzle velocity.
    let mut s = wrong();
    s.drag = t.drag;
    let mut p = Problem::new(s);
    let facts = fixing(&p, &[Elevation, Velocity], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    rel(estimate(&sol, Velocity).value, 823.0, 1e-6);
    // Both at once, from far off.
    let mut p = Problem::new(wrong());
    let facts = fixing(&p, &[Elevation, Velocity, Bc], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    rel(estimate(&sol, Velocity).value, 823.0, 1e-6);
    rel(estimate(&sol, Bc).value, BC, 1e-6);
    let (v, b) = (index(&p, Velocity), index(&p, Bc));
    assert!(sol.correlation(v, b) < -0.95, "{}", sol.correlation(v, b));
    assert!(sol.worst().unwrap().normalized().abs() < 1e-4);
}

#[test]
fn u4_velocities_at_two_distances() {
    let t = truth::<f64>();
    let speed = |d: f64| {
        Fact::measure(
            Event::distance(d),
            Measure::SpeedMps,
            t.at_distance(d).unwrap().speed_mps(),
        )
    };
    let mut s = wrong();
    s.elevation_rad = t.elevation_rad;
    let mut p = Problem::new(s);
    let facts = fixing(&p, &[Velocity, Bc], &[speed(5.0), speed(500.0)]);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(determined(&sol));
    rel(estimate(&sol, Velocity).value, 823.0, 1e-6);
    rel(estimate(&sol, Bc).value, BC, 1e-5);
}

#[test]
fn u5_chronograph_away_from_the_muzzle() {
    let obs = [Fact::measure(Event::distance(3.0), Measure::SpeedMps, 820.0).with_sigma(0.5)];
    let mut p = Problem::new(truth::<f64>());
    let facts = fixing(&p, &[Velocity], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    let v0 = sol.estimates()[0].value;
    assert!(v0 > 820.0 && v0 < 822.0, "{v0}");
    close(
        sol.shot().unwrap().at_distance(3.0).unwrap().speed_mps(),
        820.0,
        1e-6,
    );
    rel(sol.estimates()[0].sigma, 0.5, 0.01);
}

#[test]
fn u6_low_and_high_arcs() {
    // A pistol-like load, so that the high arc is quick to compute.
    let mut s = Shot::new(
        Drag::table(&G1, BallisticCoefficient::from_lb_in2(0.15)),
        350.0,
        Atmosphere::icao(0.0).unwrap(),
    );
    s.max_time_s = 120.0;
    let mut p = Problem::new(s);
    let facts = fixing(&p, &[Elevation], &[zero(400.0)]);
    p.facts = &facts;
    let low = p.solve().unwrap().estimates()[0].value;
    p.arc = Arc::High;
    let high = p.solve().unwrap().estimates()[0].value;
    assert!(low > 0.0 && low < 0.2, "{low}");
    assert!(high > 1.4 && high < 1.57, "{high}");
    for e in [low, high] {
        let mut check = s;
        check.elevation_rad = e;
        close(check.at_distance(400.0).unwrap().position_m.y, 0.0, 1e-6);
    }
    // Far beyond what the load can reach.
    let far = [Fact::measure(
        Event::distance(1000.0),
        Measure::HeightM,
        5000.0,
    )];
    let facts = fixing(&p, &[Elevation], &far);
    p.facts = &facts;
    p.arc = Arc::Low;
    let no_better = Stopped::NoImprovement;
    assert_eq!(p.solve().err(), Some(Error::NoSolution(no_better)));
    // The closest it got says what is missed, and by how much.
    let closest = p.closest().unwrap();
    assert_eq!(closest.stopped(), Some(no_better));
    let missed = closest.worst().unwrap();
    assert_eq!(missed.fact, 0);
    let height = closest.shot().unwrap().at_distance(1000.0).unwrap();
    close(height.position_m.y, 5000.0 + missed.misfit, 1e-3);
    assert!(missed.misfit < -1000.0, "{}", missed.misfit);
}

#[test]
fn u7_crosswind_from_drift() {
    let mut t = truth::<f64>();
    let wind = [WindSegment::blowing_from(
        1e4,
        4.0,
        -core::f64::consts::FRAC_PI_2,
    )];
    t.wind = &wind;
    let d = units::yards(600.0);
    let drift = t.at_distance(d).unwrap().windage_correction_rad().unwrap();
    let obs = [Fact::measure(
        Event::distance(d),
        Measure::WindageCorrectionRad,
        drift,
    )];
    let mut p = Problem::new(truth::<f64>());
    let facts = fixing(&p, &[CrosswindMps], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    close(sol.estimates()[0].value, 4.0, 1e-6);
    // 0.1 mil at 600 yd is about a quarter of a metre per second.
    let sigma = sol.estimates()[0].sigma;
    assert!(sigma > 0.1 && sigma < 0.5, "{sigma}");
}

#[test]
fn u10_one_drop_leaves_bc_and_velocity_free() {
    let t = truth::<f64>();
    let obs = [zero(units::yards(100.0)), drop_at(&t, units::yards(600.0))];
    let mut p = Problem::new(wrong());
    let facts = fixing(&p, &[Elevation, Velocity, Bc], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(!determined(&sol));
    assert_eq!(sol.rank(), 2);
    let (v, b) = (estimate(&sol, Velocity), estimate(&sol, Bc));
    assert!(v.is_free() && b.is_free());
    assert!(
        sol.worst().unwrap().normalized().abs() < 1e-4,
        "fits the data"
    );
    // The observed drop is still known; drop elsewhere is not.
    let at = |y: f64| {
        sol.predict(
            Event::distance(units::yards(y)),
            Measure::ElevationCorrectionRad,
        )
    };
    assert!(at(600.0).unwrap().sigma < 2e-4);
    assert!(at(1000.0).unwrap().sigma.is_infinite());
}

#[test]
fn bc_and_pressure_are_indistinguishable() {
    let t = truth::<f64>();
    let obs: Vec<_> = [300.0, 600.0, 900.0]
        .iter()
        .map(|&d| drop_at(&t, d))
        .collect();
    let mut p = Problem::new(t);
    p.weather = Some(Weather::from_sea_level_pressure(101_325.0, 0.0, 288.15, 0.0).unwrap());
    let facts = fixing(&p, &[Bc, StationPressurePa], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(!determined(&sol));
    assert!(sol.estimates().iter().all(|e| e.is_free()));
    // A prior on pressure settles it.
    let mut with_prior = obs.clone();
    with_prior.push(Fact::input(StationPressurePa, 101_325.0, 300.0));
    let facts = fixing(&p, &[Bc], &with_prior);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(overdetermined(&sol));
    rel(estimate(&sol, Bc).value, BC, 1e-6);
    // Drag sees only BC / density, so BC's uncertainty is that of the ratio
    // (as if pressure were exact) combined with that of pressure.
    let exact = fixing(&p, &[Bc], &obs);
    p.facts = &exact;
    let ratio = p.solve().unwrap().estimates()[0].sigma / BC;
    let pressure = 300.0 / 101_325.0;
    rel(
        estimate(&sol, Bc).sigma / BC,
        (ratio * ratio + pressure * pressure).sqrt(),
        0.01,
    );
}

#[test]
fn a_bad_observation_is_the_worst_of_the_closest_fit() {
    let t = truth::<f64>();
    let mut obs = vec![zero(units::yards(100.0))];
    for y in [300.0, 500.0, 700.0, 900.0] {
        obs.push(drop_at(&t, units::yards(y)));
    }
    obs[3].value += units::mil(2.0); // a misread target
    let mut p = Problem::new(t);
    let facts = fixing(&p, &[Elevation, Bc], &obs);
    p.facts = &facts;
    assert!(matches!(p.solve(), Err(Error::NoSolution(_))));
    let sol = p.closest().unwrap();
    assert_eq!(sol.worst().unwrap().fact, 3);
}

#[test]
fn weak_data_gives_a_wide_but_finite_uncertainty() {
    let t = truth::<f64>();
    let obs = [
        zero(units::yards(100.0)),
        drop_at(&t, units::yards(200.0)),
        drop_at(&t, units::yards(300.0)),
    ];
    let mut p = Problem::new(t);
    let facts = fixing(&p, &[Elevation, Bc], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    // Drops at 200 and 300 yd hardly tell BCs apart: more than ±10 %.
    let bc = estimate(&sol, Bc);
    assert!(bc.sigma.is_finite() && bc.sigma > 0.1 * bc.value);
    assert!(estimate(&sol, Elevation).sigma < 1e-3);
}

#[test]
fn failures_say_why() {
    let t = truth::<f64>();
    let mut p = Problem::new(t);

    // A speed above the fastest muzzle velocity allowed sends it to the limit.
    let fast = [Fact::measure(
        Event::distance(3.0),
        Measure::SpeedMps,
        3500.0,
    )];
    let facts = fixing(&p, &[Velocity], &fast);
    p.facts = &facts;
    let at_bound = Stopped::AtBound(Unknown {
        shot: 0,
        quantity: Velocity,
    });
    assert_eq!(p.solve().err(), Some(Error::NoSolution(at_bound)));
    // The closest fit is the limit itself.
    let closest = p.closest().unwrap();
    assert_eq!(closest.stopped(), Some(at_bound));
    assert_eq!(closest.estimates()[0].value, 3000.0);

    let no_weather = [Fact::input(TemperatureK, 288.0, 1.0)];
    p.facts = &no_weather;
    assert_eq!(p.solve().err(), Some(Error::InvalidInput("weather")));

    let energy = [Fact::measure(
        Event::distance(100.0),
        Measure::EnergyJ,
        3000.0,
    )];
    p.facts = &energy;
    assert_eq!(p.solve().err(), Some(Error::InvalidInput("mass_kg")));

    let far = fixing(&p, &[], &[zero(1e6)]);
    p.facts = &far;
    let not_reached = Error::NoSolution(Stopped::NotReached);
    assert_eq!(p.solve().err(), Some(not_reached));
    assert_eq!(p.closest().err(), Some(not_reached));
    assert_eq!(p.analyse().err(), Some(not_reached));
}

#[test]
fn no_unknowns_just_checks_the_data() {
    let t = truth::<f64>();
    let mut p = Problem::new(t);
    let facts = fixing(&p, &[], &[drop_at(&t, 500.0)]);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(overdetermined(&sol));
    assert!(sol.worst().unwrap().misfit.abs() < 1e-12);
}

#[test]
fn weather_and_events() {
    // Temperature from the time of flight to 800 m, and an energy check.
    let mut t = truth::<f64>();
    let hot = Weather::from_sea_level_pressure(101_325.0, 0.0, 308.15, 0.5).unwrap();
    t.atmosphere = hot.atmosphere().unwrap();
    let tof = t.at_distance(800.0).unwrap().time_s;
    let subsonic = t
        .fly()
        .unwrap()
        .advance_to(Event::mach_below(1.0))
        .unwrap()
        .position_m
        .x;
    let obs = [
        Fact::measure(Event::distance(800.0), Measure::TimeS, tof).with_sigma(1e-4),
        Fact::measure(Event::mach_below(1.0), Measure::DistanceM, subsonic),
    ];
    let mut p = Problem::new(truth::<f64>());
    // The search starts from the weather's 280 K.
    p.weather = Some(Weather {
        temperature_k: 280.0,
        ..hot
    });
    let facts = fixing(&p, &[TemperatureK], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    close(sol.estimates()[0].value, 308.15, 1e-4);
    assert!(overdetermined(&sol));
}

#[test]
fn single_precision_solves_too() {
    // A5: derivatives stay accurate in f32.
    let t64 = truth::<f64>();
    let obs: Vec<Fact<f64>> = [100.0, 300.0, 600.0, 800.0, 1000.0]
        .iter()
        .map(|&y| drop_at(&t64, units::yards(y)).with_sigma(5e-5))
        .collect();
    let obs32: Vec<Fact<f32>> = obs
        .iter()
        .map(|f| match f.subject {
            Subject::Measure(m, at) => Fact::measure(
                Event::distance(at.as_distance().unwrap() as f32),
                m,
                f.value as f32,
            )
            .with_sigma(5e-5),
            _ => unreachable!(),
        })
        .collect();
    let start = |s: &mut Shot<'static, f64>| {
        s.muzzle_velocity_mps = 780.0;
        s.drag = Drag::table(&G7, BallisticCoefficient::from_kg_m2(180.0));
    };
    let mut s32 = truth::<f32>();
    s32.muzzle_velocity_mps = 780.0;
    s32.drag = Drag::table(&G7, BallisticCoefficient::from_kg_m2(180.0));
    let mut p = Problem::new(s32);
    let facts = fixing(&p, &[Elevation, Velocity, Bc], &obs32);
    p.facts = &facts;
    let single = p.solve().unwrap();
    // The same problem in f64.
    let mut s64 = truth::<f64>();
    start(&mut s64);
    let mut p = Problem::new(s64);
    let facts = fixing(&p, &[Elevation, Velocity, Bc], &obs);
    p.facts = &facts;
    let double = p.solve().unwrap();
    assert_eq!(determined(&single), determined(&double));
    for (s, d) in single.estimates().iter().zip(double.estimates()) {
        // f32 adds ~0.05 mil of its own at 1000 m, the size of the noise
        // assumed, so the answers differ by up to about 1σ.
        assert!((s.value as f64 - d.value).abs() < d.sigma, "{s:?} {d:?}");
        rel(s.sigma as f64, d.sigma, 0.01);
    }
}

#[test]
fn dual_derivatives_match_finite_differences() {
    let height = |v0: f64, bc: f64| {
        let mut s = truth::<f64>();
        s.muzzle_velocity_mps = v0;
        s.drag = Drag::table(&G7, BallisticCoefficient::from_kg_m2(bc));
        s.at_distance(700.0).unwrap().position_m.y
    };
    type D = Dual<f64, 2>;
    let t = truth::<f64>();
    let s = Shot {
        drag: Drag::table(&G7, BallisticCoefficient::from_kg_m2(D::variable(BC, 1))),
        muzzle_velocity_mps: D::variable(823.0, 0),
        atmosphere: Atmosphere::icao(D::from(0.0)).unwrap(),
        wind: &[],
        sight_height_m: D::from(t.sight_height_m),
        look_angle_rad: D::from(0.0),
        elevation_rad: D::from(t.elevation_rad),
        azimuth_rad: D::from(0.0),
        gravity_mps2: D::from(t.gravity_mps2),
        step_m: D::from(t.step_m),
        max_time_s: D::from(t.max_time_s),
    };
    let y = s.at_distance(D::from(700.0)).unwrap().position_m.y;
    let (dv, db) = (1e-3, 1e-3);
    let fd_v = (height(823.0 + dv, BC) - height(823.0 - dv, BC)) / (2.0 * dv);
    let fd_b = (height(823.0, BC + db) - height(823.0, BC - db)) / (2.0 * db);
    close(y.value, height(823.0, BC), 1e-12);
    rel(y.derivatives[0], fd_v, 1e-6);
    rel(y.derivatives[1], fd_b, 1e-6);
}

/// A small, fixed random number generator, so the test is repeatable.
struct Noise(u64);

impl Noise {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gaussian(&mut self) -> f64 {
        let (u, v) = (self.uniform().max(1e-300), self.uniform());
        (-2.0 * u.ln()).sqrt() * (2.0 * core::f64::consts::PI * v).cos()
    }
}

#[test]
fn reported_uncertainty_matches_monte_carlo() {
    // Q4: fit noisy data many times; the spread should match the reported σ.
    let t = truth::<f64>();
    let sigma = units::mil(0.05);
    let distances = [300.0, 600.0, 1000.0].map(units::yards);
    let clean: Vec<_> = distances.iter().map(|&d| drop_at(&t, d)).collect();
    let mut noise = Noise(0x9e37_79b9_7f4a_7c15);
    let trials = 300;
    let (mut sum, mut sum_sq, mut reported) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    for _ in 0..trials {
        let mut obs = vec![zero(units::yards(100.0)).with_sigma(sigma * 91.44)];
        obs[0].value = noise.gaussian() * sigma * 91.44;
        for o in &clean {
            obs.push(Fact {
                value: o.value + noise.gaussian() * sigma,
                sigma,
                ..*o
            });
        }
        let mut p = Problem::new(t);
        let facts = fixing(&p, &[Elevation, Velocity, Bc], &obs);
        p.facts = &facts;
        let sol = p.solve().unwrap();
        for (k, q) in [Velocity, Bc].into_iter().enumerate() {
            let e = estimate(&sol, q);
            sum[k] += e.value;
            sum_sq[k] += e.value * e.value;
            reported[k] += e.sigma / trials as f64;
        }
    }
    for k in 0..2 {
        let mean = sum[k] / trials as f64;
        let spread = (sum_sq[k] / trials as f64 - mean * mean).sqrt();
        println!("spread {spread:.4} reported {:.4}", reported[k]);
        // 300 trials pin a standard deviation to about ±4 % (1σ).
        rel(spread, reported[k], 0.15);
    }
}

#[test]
fn analyse_counts_freedom_without_solving() {
    let t = truth::<f64>();
    let obs = [zero(units::yards(100.0)), drop_at(&t, units::yards(600.0))];
    let mut p = Problem::new(wrong());
    let facts = fixing(&p, &[Elevation, Velocity, Bc], &obs);
    p.facts = &facts;
    let a = p.analyse().unwrap();
    assert_eq!((a.unknowns, a.constraints, a.rank), (3, 2, 2));
    assert_eq!(a.free_count(), 1);
    assert!(a.is_free(index(&p, Velocity)) && a.is_free(index(&p, Bc)));
    // Every input unknown at once is allowed, for checking.
    p.weather = Some(Weather::from_sea_level_pressure(101_325.0, 0.0, 288.15, 0.5).unwrap());
    p.mass_kg = Some(0.01);
    p.altitude_m = Some(0.0);
    p.facts = &obs;
    assert_eq!(p.analyse().unwrap().unknowns, Quantity::COUNT);
    // Mass and altitude change nothing here, so they are free too.
    assert_eq!(p.analyse().unwrap().free_count(), 11);
}

#[test]
fn a_combination_wider_than_its_valid_range_is_free() {
    // Two drops fit BC alone. Freeing the tailwind as well adds a direction
    // the data barely constrains: its 1σ is wider than the tailwind's whole
    // valid range, so it counts as free rather than sending the fit to a
    // bound.
    let t = truth::<f64>();
    let mut obs = vec![zero(units::yards(100.0))];
    for y in [600.0, 1000.0] {
        obs.push(drop_at(&t, units::yards(y)));
    }
    obs[2].value += units::mil(0.05);
    let mut p = Problem::new(t);
    let facts = fixing(&p, &[Elevation, Bc, TailwindMps], &obs);
    p.facts = &facts;
    assert_eq!(p.analyse().unwrap().free_count(), 1);
    let sol = p.solve().unwrap();
    assert!(!determined(&sol));
    let (e, b, w) = (
        estimate(&sol, Elevation),
        estimate(&sol, Bc),
        estimate(&sol, TailwindMps),
    );
    assert!(b.is_free() && w.is_free() && !e.is_free());
    // The solver takes no steps along the free direction, so the tailwind
    // stays far from the ±100 m/s bound it would otherwise be driven to.
    assert!(w.value.abs() < 5.0, "{}", w.value);
    // A prediction that depends on the free direction names its unknowns,
    // and not the elevation, which the facts fix.
    let far = sol
        .predict(Event::distance(units::yards(1000.0)), Measure::SpeedMps)
        .unwrap();
    assert!(far.sigma.is_infinite());
    let named = |p: &Prediction<f64>| -> Vec<Quantity> {
        sol.estimates()
            .iter()
            .zip(p.free)
            .filter(|&(_, f)| f)
            .map(|(e, _)| e.quantity)
            .collect()
    };
    assert_eq!(named(&far), [Bc, TailwindMps]);
}

#[test]
fn crossings_carry_uncertainty_and_agree_with_predictions() {
    let mut shot = truth::<f64>();
    shot.elevation_rad = 0.0;
    let mut p = Problem::new(shot);
    p.mass_kg = Some(0.009);
    let facts = fixing(
        &p,
        &[Elevation],
        &[zero(200.0), Fact::input(Velocity, 823.0, 5.0)],
    );
    p.facts = &facts;
    let s = p.solve().unwrap();

    let blank = Crossing {
        direction: Direction::Either,
        prediction: Prediction {
            value: 0.0,
            sigma: 0.0,
            free: [false; problem::MAX_UNKNOWNS],
        },
    };
    let mut out = [blank; 4];
    let found = s
        .crossings(Measure::HeightM, 0.0, Measure::DistanceM, &mut out)
        .unwrap();
    assert_eq!(
        found,
        Crossings {
            count: 2,
            complete: true
        }
    );
    let near = s.predict(Event::near_zero(), Measure::DistanceM).unwrap();
    let far = s.predict(Event::far_zero(), Measure::DistanceM).unwrap();
    assert_eq!(out[0].direction, Direction::Rising);
    assert_eq!((out[0].prediction, out[1].prediction), (near, far));
    assert!(near.sigma > 0.0 && near.sigma.is_finite());

    // An energy is the speed that gives it.
    let energy = 1500.0;
    let speed = (2.0 * energy / 0.009_f64).sqrt();
    s.crossings(Measure::EnergyJ, energy, Measure::DistanceM, &mut out)
        .unwrap();
    let by_speed = s
        .predict(
            Event::Crossing(Measure::SpeedMps, speed, Direction::Falling),
            Measure::DistanceM,
        )
        .unwrap();
    close(out[0].prediction.value, by_speed.value, 1e-9);
    close(out[0].prediction.sigma, by_speed.sigma, 1e-9);
    let by_energy = s
        .predict(
            Event::Crossing(Measure::EnergyJ, energy, Direction::Either),
            Measure::SpeedMps,
        )
        .unwrap();
    close(by_energy.value, speed, 1e-6);

    // Never reached: no crossings, and the extent says why.
    let found = s
        .crossings(Measure::EnergyJ, 1e6, Measure::DistanceM, &mut out)
        .unwrap();
    assert_eq!(found.count, 0);
    let e = s.extent(Measure::EnergyJ).unwrap();
    close(e.first, 0.5 * 0.009 * 823.0 * 823.0, 1e-6);

    // Too small an output says there are more.
    let found = s
        .crossings(Measure::HeightM, 0.0, Measure::DistanceM, &mut out[..1])
        .unwrap();
    assert_eq!(
        found,
        Crossings {
            count: 1,
            complete: false
        }
    );
}

#[test]
fn mach_predictions_carry_an_uncertainty() {
    // Velocity known to ±5 m/s and BC to ±3 %: the Mach number at 1000 yd is
    // uncertain by however much those move it.
    let (sv, sb) = (5.0, 0.03 * BC);
    let obs = [
        zero(units::yards(100.0)),
        Fact::input(Velocity, 823.0, sv),
        Fact::input(Bc, BC, sb),
    ];
    let mut p = Problem::new(truth());
    let facts = fixing(&p, &[Elevation], &obs);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    let at = Event::distance(units::yards(1000.0));
    let mach = sol.predict(at, Measure::Mach).unwrap();
    // The value is the forward model's.
    let forward = sol
        .shot()
        .unwrap()
        .at_distance(units::yards(1000.0))
        .unwrap();
    close(mach.value, forward.mach, 1e-9);
    // The σ matches finite differences, with the elevation rezeroed each time.
    let mach_with = |v: f64, bc: f64| {
        let mut s = truth::<f64>();
        s.muzzle_velocity_mps = v;
        s.drag = Drag::table(&G7, BallisticCoefficient::from_kg_m2(bc));
        s.elevation_rad = s.zero_elevation(units::yards(100.0), 0.0).unwrap();
        s.at_distance(units::yards(1000.0)).unwrap().mach
    };
    let dv = (mach_with(823.0 + 0.5, BC) - mach_with(823.0 - 0.5, BC)) / 1.0;
    let db = (mach_with(823.0, BC * 1.005) - mach_with(823.0, BC * 0.995)) / (0.01 * BC);
    let expected = (dv * sv).hypot(db * sb);
    assert!(expected > 0.005, "{expected}");
    rel(mach.sigma, expected, 0.02);
    // A measured Mach number is typically known to ±0.01.
    let o = Fact::measure(at, Measure::Mach, 1.3);
    close(o.sigma, problem::DEFAULT_MACH_SIGMA, 0.0);
}

#[test]
fn mass_is_an_input_an_energy_can_find() {
    let t = truth::<f64>();
    let mass = 0.009;
    let energy = 0.5 * mass * t.at_distance(300.0).unwrap().speed_mps().powi(2);
    let mut p = Problem::new(t);
    // A rough idea of the mass, and an energy measured to 0.1 %.
    p.mass_kg = Some(0.01);
    let facts = fixing(
        &p,
        &[],
        &[
            Fact::input(Quantity::MassKg, 0.01, 0.002),
            Fact::measure(Event::distance(300.0), Measure::EnergyJ, energy)
                .with_sigma(energy * 1e-3),
        ],
    );
    p.facts = &facts;
    let sol = p.solve().unwrap();
    let m = estimate(&sol, Quantity::MassKg);
    rel(m.value, mass, 2e-3);
    rel(m.sigma, mass * 1e-3, 0.05);
    // Without a mass, the problem has none to solve for.
    p.mass_kg = None;
    assert_eq!(p.solve().unwrap_err(), Error::InvalidInput("mass_kg"));
}

#[test]
fn a_wind_by_speed_and_direction_finds_the_crosswind_and_tailwind() {
    // 4 m/s from 2 o'clock (60° right of the target).
    let (speed, from) = (4.0, 60f64.to_radians());
    let wind = |speed: f64| {
        [
            Fact::derived(Derived::WindFromRad(from), speed, 0.0),
            Fact::derived(
                Derived::WindFromRad(from + core::f64::consts::FRAC_PI_2),
                0.0,
                0.0,
            ),
        ]
    };
    let p = Problem::new(truth::<f64>());
    let facts = wind(speed);
    let facts = fixing(&p, &[CrosswindMps, TailwindMps], &facts);
    let mut p = p;
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(determined(&sol));
    close(
        estimate(&sol, CrosswindMps).value,
        -speed * from.sin(),
        1e-6,
    );
    close(estimate(&sol, TailwindMps).value, -speed * from.cos(), 1e-6);
    // No wind at all is no special case: both parts stay smooth.
    let calm = wind(0.0);
    let facts = fixing(&p, &[CrosswindMps, TailwindMps], &calm);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(determined(&sol));
    close(estimate(&sol, CrosswindMps).value, 0.0, 1e-6);
    close(estimate(&sol, TailwindMps).value, 0.0, 1e-6);
}

#[test]
fn a_sea_level_pressure_finds_the_station_pressure_from_the_altitude() {
    let altitude = 1500.0;
    let expected = Weather::from_sea_level_pressure(101_000.0, altitude, 288.15, 0.0)
        .unwrap()
        .station_pressure_pa;
    let mut p = Problem::new(truth::<f64>());
    p.weather = Some(Weather::from_sea_level_pressure(101_325.0, 0.0, 288.15, 0.5).unwrap());
    p.altitude_m = Some(altitude);
    let slp = Fact::derived(Derived::SeaLevelPressurePa, 101_000.0, 0.0);
    let facts = fixing(&p, &[StationPressurePa], &[slp]);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    rel(estimate(&sol, StationPressurePa).value, expected, 1e-6);
    // Without an altitude, there is no sea-level pressure.
    p.altitude_m = None;
    assert_eq!(p.solve().unwrap_err(), Error::InvalidInput("altitude_m"));
}

// Shots: several shots solved together, sharing every input a shot does not
// change.

fn change(shot: usize, quantity: Quantity) -> Unknown {
    Unknown { shot, quantity }
}

#[test]
fn a_second_shot_with_its_own_elevation_finds_another_zero() {
    let t = truth::<f64>();
    let mut p = Problem::new(t);
    let changes = [change(1, Elevation)];
    p.changes = &changes;
    let given = [
        zero(units::yards(100.0)),
        zero(units::yards(200.0)).in_shot(1),
    ];
    let facts = fixing(&p, &[Elevation], &given);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(determined(&sol));
    assert_eq!(sol.estimates().len(), 2);
    let expected = t.zero_elevation(units::yards(200.0), 0.0).unwrap();
    close(sol.value(Elevation).unwrap(), t.elevation_rad, 1e-7);
    close(sol.value_in(1, Elevation).unwrap(), expected, 1e-7);
    assert_eq!(sol.estimate_in(1, Elevation).unwrap().shot, 1);
    // A shot that does not change an input shares the first shot's.
    assert_eq!(sol.estimate_in(1, Velocity).copied(), None);
    close(sol.value_in(1, Velocity).unwrap(), 823.0, 1e-9);
    let at = Event::distance(units::yards(200.0));
    let height = sol.predict_in(1, at, Measure::HeightM).unwrap();
    close(height.value, 0.0, 1e-6);
    let first = sol.predict(at, Measure::HeightM).unwrap();
    assert!(first.value < -0.01, "{}", first.value);
}

#[test]
fn shots_share_what_they_do_not_change() {
    // Velocity is learned from a drop in the second shot alone, whose
    // elevation is known; the first shot's elevation then follows from its
    // zero and that velocity.
    let t = truth::<f64>();
    let mut moved = t;
    moved.elevation_rad = t.zero_elevation(units::yards(200.0), 0.0).unwrap();
    let mut p = Problem::new(t);
    let changes = [change(1, Elevation)];
    p.changes = &changes;
    let given = [
        zero(units::yards(100.0)),
        Fact::exact(Elevation, moved.elevation_rad).in_shot(1),
        drop_at(&moved, units::yards(600.0)).in_shot(1),
    ];
    let facts = fixing(&p, &[Elevation, Velocity], &given);
    p.facts = &facts;
    let sol = p.solve().unwrap();
    assert!(determined(&sol));
    close(sol.value(Velocity).unwrap(), 823.0, 0.01);
    close(sol.value(Elevation).unwrap(), t.elevation_rad, 1e-7);
    close(
        sol.value_in(1, Elevation).unwrap(),
        moved.elevation_rad,
        1e-12,
    );
    let shot = sol.shot_in(1).unwrap();
    close(shot.elevation_rad, moved.elevation_rad, 1e-12);
}

#[test]
fn shots_out_of_range_are_unreadable() {
    let mut p = Problem::new(truth::<f64>());
    let changes = [change(0, Elevation)];
    p.changes = &changes;
    assert_eq!(p.solve().unwrap_err(), Error::InvalidInput("shot"));
    p.changes = &[];
    let facts = [zero(units::yards(100.0)).in_shot(problem::MAX_SHOTS)];
    p.facts = &facts;
    assert_eq!(p.solve().unwrap_err(), Error::InvalidInput("shot"));
}
