// SPDX-License-Identifier: GPL-3.0-or-later
//! How well drops at various distances determine BC and muzzle velocity:
//! `cargo run --release --example uncertainty`
//!
//! Reproduces the table in REQUIREMENTS.md §4.2: G7 0.300, 823 m/s, 100 yd
//! zero, drops measured to 0.05 mil (1σ).
use backsight_core::*;

fn main() -> Result<(), Error> {
    let bc = BallisticCoefficient::from_lb_in2(0.300);
    let mut truth = Shot::new(Drag::table(&G7, bc), 823.0_f64, Atmosphere::icao(0.0)?);
    truth.sight_height_m = 0.05;
    truth.elevation_rad = truth.zero_elevation(units::yards(100.0), 0.0)?;

    println!("drops at (yd)        BC alone   BC with v0   v0 with BC   correlation  status");
    for yards in [
        &[200.0, 300.0][..],
        &[300.0, 600.0],
        &[600.0, 1000.0],
        &[300.0, 600.0, 800.0, 1000.0],
    ] {
        // Exact data, so the fit lands on the truth; only the uncertainty matters.
        let mut observations = vec![Observation::zero(units::yards(100.0)).with_sigma(1e-6)];
        for &y in yards {
            let at = Event::distance(units::yards(y));
            let drop = truth
                .fly()?
                .advance_to(at)?
                .elevation_correction_rad()
                .unwrap();
            observations.push(
                Observation::new(at, Measure::ElevationCorrectionRad, drop)
                    .with_sigma(units::mil(0.05)),
            );
        }
        let alone = [
            Unknown::new(Quantity::ElevationRad),
            Unknown::new(Quantity::BallisticCoefficientKgM2),
        ];
        let both = [
            Unknown::new(Quantity::ElevationRad),
            Unknown::new(Quantity::BallisticCoefficientKgM2),
            Unknown::new(Quantity::MuzzleVelocityMps),
        ];
        let mut problem = Problem::new(truth);
        problem.observations = &observations;
        problem.unknowns = &alone;
        let a = problem.solve()?;
        problem.unknowns = &both;
        let b = problem.solve()?;
        let rel =
            |s: &Solution<f64>, i: usize| 100.0 * s.estimates()[i].sigma / s.estimates()[i].value;
        println!(
            "{:20} {:7.1} %  {:9.1} %  {:9.1} %   {:9.3}    {:?}",
            format!("{yards:?}"),
            rel(&a, 1),
            rel(&b, 1),
            rel(&b, 2),
            b.correlation(1, 2),
            b.status()
        );
    }
    Ok(())
}
