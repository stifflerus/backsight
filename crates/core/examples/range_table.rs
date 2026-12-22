// SPDX-License-Identifier: GPL-3.0-or-later
//! Prints a range table: `cargo run --release --example range_table`
use backsight_core::*;

fn main() -> Result<(), Error> {
    let wind = [WindSegment::blowing_from(
        units::yards(1000.0),
        units::miles_per_hour(10.0),
        units::degrees(90.0),
    )];
    let bc = BallisticCoefficient::from_lb_in2(0.300);
    let mut shot = Shot::new(Drag::table(&G7, bc), 823.0_f64, Atmosphere::icao(0.0)?);
    shot.sight_height_m = 0.05;
    shot.elevation_rad = shot.zero_elevation(units::yards(100.0), 0.0)?;
    shot.wind = &wind;

    println!("G7 0.300, 823 m/s, 100 yd zero, ICAO sea level, 10 mph from the right");
    println!("  yd    up mil  right mil    m/s   Mach   time s");
    for row in shot.range_table(
        units::yards(100.0),
        units::yards(1000.0),
        units::yards(100.0),
    )? {
        let s = row?;
        println!(
            "{:4.0}  {:8.2}  {:9.2}  {:5.0}  {:5.2}  {:7.3}",
            units::to_yards(s.position_m.x),
            units::to_mil(s.elevation_correction_rad().unwrap_or(0.0)),
            units::to_mil(s.windage_correction_rad().unwrap_or(0.0)),
            s.speed_mps(),
            s.mach,
            s.time_s
        );
    }
    Ok(())
}
