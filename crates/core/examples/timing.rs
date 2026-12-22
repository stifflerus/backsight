// SPDX-License-Identifier: GPL-3.0-or-later
//! Times a 1000 m trajectory and some solves: `cargo run --release --example timing`
use backsight_core::*;
use std::{hint::black_box, time::Instant};

fn time<T>(what: &str, runs: u32, mut f: impl FnMut() -> T) {
    let start = Instant::now();
    for _ in 0..runs {
        black_box(f());
    }
    let each = start.elapsed().as_secs_f64() / runs as f64;
    println!("{:8.1} µs  {what}", each * 1e6);
}

fn main() -> Result<(), Error> {
    let bc = BallisticCoefficient::from_lb_in2(0.300);
    let mut shot = Shot::new(Drag::table(&G7, bc), 823.0_f64, Atmosphere::icao(0.0)?);
    shot.sight_height_m = 0.05;
    time("1000 m trajectory", 1000, || {
        black_box(shot).at_distance(1000.0)
    });

    let zero = [Observation::zero(units::yards(100.0))];
    let elevation = [Unknown::new(Quantity::ElevationRad)];
    let mut p = Problem::new(shot);
    p.observations = &zero;
    p.unknowns = &elevation;
    time("zero: 1 unknown", 200, || black_box(p).solve());

    let zeroed = p.solve()?;
    let truth = zeroed.shot()?;
    let mut drops = vec![zero[0]];
    for d in [300.0, 600.0, 1000.0] {
        let at = Event::Distance(units::yards(d));
        let value = truth
            .fly()?
            .advance_to(at)?
            .elevation_correction_rad()
            .unwrap();
        drops.push(Observation::new(at, Measure::ElevationCorrectionRad, value));
    }
    let two = [
        Unknown::new(Quantity::ElevationRad),
        Unknown::new(Quantity::BallisticCoefficientKgM2).with_guess(180.0),
    ];
    let three = [
        two[0],
        two[1],
        Unknown::new(Quantity::MuzzleVelocityMps).with_guess(780.0),
    ];
    p.observations = &drops;
    p.unknowns = &two;
    let evaluations = p.solve()?.evaluations();
    time(
        &format!("BC from 3 drops: 2 unknowns, {evaluations} evaluations"),
        100,
        || black_box(p).solve(),
    );
    p.unknowns = &three;
    let evaluations = p.solve()?.evaluations();
    time(
        &format!("BC and v0 from 3 drops: 3 unknowns, {evaluations} evaluations"),
        100,
        || black_box(p).solve(),
    );
    Ok(())
}
