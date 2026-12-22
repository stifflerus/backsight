// SPDX-License-Identifier: GPL-3.0-or-later
//! Times a 1000 m trajectory: `cargo run --release --example timing`
use backsight_core::*;
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), Error> {
    let bc = BallisticCoefficient::from_lb_in2(0.300);
    let shot = Shot::new(Drag::table(&G7, bc), 823.0_f64, Atmosphere::icao(0.0)?);
    let start = Instant::now();
    for _ in 0..1000 {
        black_box(black_box(shot).at_distance(1000.0)?);
    }
    println!(
        "{:.1} µs per trajectory",
        start.elapsed().as_secs_f64() * 1e3
    );
    Ok(())
}
