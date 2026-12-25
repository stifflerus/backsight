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

    let zero = Fact::measure(Event::distance(units::yards(100.0)), Measure::HeightM, 0.0);
    let mut p = Problem::new(shot);
    let facts: Vec<_> = core::iter::once(zero)
        .chain(p.shot_facts(&[Quantity::ElevationRad]))
        .collect();
    p.facts = &facts;
    time("zero: 1 unknown", 200, || black_box(p).solve());

    // The same zero as the command line poses it: every given value a prior
    // with its default uncertainty, so all of them are unknowns too.
    use Quantity::*;
    let windage = Fact::measure(Event::distance(units::yards(100.0)), Measure::WindageM, 0.0);
    let priors: Vec<_> = [zero, windage]
        .into_iter()
        .chain([
            Fact::input(MuzzleVelocityMps, 823.0, 8.23),
            Fact::input(BallisticCoefficientKgM2, bc.kg_m2(), 0.05 * bc.kg_m2()),
            Fact::input(SightHeightM, 0.05, 0.001),
        ])
        .chain(p.shot_facts(&[
            ElevationRad,
            AzimuthRad,
            MuzzleVelocityMps,
            BallisticCoefficientKgM2,
            SightHeightM,
        ]))
        .collect();
    let mut wide = p;
    wide.facts = &priors;
    let n = wide.unknowns().1;
    time(&format!("zero with priors: {n} unknowns"), 200, || {
        black_box(wide).solve()
    });

    let zeroed = p.solve()?;
    let truth = zeroed.shot()?;
    let mut drops = vec![zero];
    for d in [300.0, 600.0, 1000.0] {
        let at = Event::distance(units::yards(d));
        let value = truth
            .fly()?
            .advance_to(at)?
            .elevation_correction_rad()
            .unwrap();
        drops.push(Fact::measure(at, Measure::ElevationCorrectionRad, value));
    }
    // The search starts from a wrong BC and velocity.
    let mut start = shot;
    start.drag = Drag::table(&G7, BallisticCoefficient::from_kg_m2(180.0));
    start.muzzle_velocity_mps = 780.0;
    let mut p = Problem::new(start);
    let mut two = drops.clone();
    two.push(Fact::exact(Quantity::MuzzleVelocityMps, 823.0));
    two.extend(p.shot_facts(&[
        Quantity::ElevationRad,
        Quantity::BallisticCoefficientKgM2,
        Quantity::MuzzleVelocityMps,
    ]));
    let mut three = drops;
    three.extend(p.shot_facts(&[
        Quantity::ElevationRad,
        Quantity::BallisticCoefficientKgM2,
        Quantity::MuzzleVelocityMps,
    ]));
    p.facts = &two;
    let evaluations = p.solve()?.evaluations();
    time(
        &format!("BC from 3 drops: 2 unknowns, {evaluations} evaluations"),
        100,
        || black_box(p).solve(),
    );
    p.facts = &three;
    let evaluations = p.solve()?.evaluations();
    time(
        &format!("BC and v0 from 3 drops: 3 unknowns, {evaluations} evaluations"),
        100,
        || black_box(p).solve(),
    );
    Ok(())
}
