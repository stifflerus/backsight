// SPDX-License-Identifier: GPL-3.0-or-later
//! How well drops at various distances determine BC and muzzle velocity:
//! `cargo run --release --example uncertainty`
//!
//! Reproduces the table in REQUIREMENTS.md §4.2: G7 0.300, 823 m/s, 100 yd
//! zero, drops measured to 0.05 mil (1σ).
use backsight_core::*;

/// Solves for `unknown` from `observations`, with every other input as in
/// `shot`.
fn solve(
    shot: Shot<'static, f64>,
    observations: &[Fact<f64>],
    unknown: &[Quantity],
) -> Result<Solution<'static, f64>, Error> {
    let mut problem = Problem::new(shot);
    let facts: Vec<_> = observations
        .iter()
        .copied()
        .chain(problem.shot_facts(unknown))
        .collect();
    problem.facts = facts.leak();
    problem.solve()
}

fn main() -> Result<(), Error> {
    let bc = BallisticCoefficient::from_lb_in2(0.300);
    let mut truth = Shot::new(Drag::table(&G7, bc), 823.0_f64, Atmosphere::icao(0.0)?);
    truth.sight_height_m = 0.05;
    truth.elevation_rad = truth.zero_elevation(units::yards(100.0), 0.0)?;

    println!("drops at (yd)        BC alone   BC with v0   v0 with BC   correlation  χ²");
    for yards in [
        &[200.0, 300.0][..],
        &[300.0, 600.0],
        &[600.0, 1000.0],
        &[300.0, 600.0, 800.0, 1000.0],
    ] {
        // Exact data, so the fit lands on the truth; only the uncertainty matters.
        let mut observations = vec![
            Fact::measure(Event::distance(units::yards(100.0)), Measure::HeightM, 0.0)
                .with_sigma(1e-6),
        ];
        for &y in yards {
            let at = Event::distance(units::yards(y));
            let drop = truth
                .fly()?
                .advance_to(at)?
                .elevation_correction_rad()
                .unwrap();
            observations.push(
                Fact::measure(at, Measure::ElevationCorrectionRad, drop)
                    .with_sigma(units::mil(0.05)),
            );
        }
        use Quantity::{BallisticCoefficientKgM2 as Bc, ElevationRad, MuzzleVelocityMps as V0};
        let a = solve(truth, &observations, &[ElevationRad, Bc])?;
        let b = solve(truth, &observations, &[ElevationRad, Bc, V0])?;
        let rel = |s: &Solution<f64>, q| {
            let e = s.estimate(q).unwrap();
            100.0 * e.sigma / e.value
        };
        let (v, bc) = (0, 1); // registry order: velocity, then BC
        println!(
            "{:20} {:7.1} %  {:9.1} %  {:9.1} %   {:9.3}    {:.1}",
            format!("{yards:?}"),
            rel(&a, Bc),
            rel(&b, Bc),
            rel(&b, V0),
            b.correlation(v, bc),
            b.chi_squared()
        );
    }
    Ok(())
}
