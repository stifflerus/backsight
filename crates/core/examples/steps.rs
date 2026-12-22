// SPDX-License-Identifier: GPL-3.0-or-later
//! Shows how step length affects drop error, in mil: `cargo run --release --example steps`
use backsight_core::*;

fn drop<R: Real>(table: &DragTable<'static>, bc: f64, v0: f64, range: f64, step: f64) -> f64
where
    f64: From<R>,
{
    let c = R::from_f64;
    let bc = BallisticCoefficient::from_lb_in2(c(bc));
    let air = Atmosphere::icao(c(0.0)).unwrap();
    let mut s = Shot::new(Drag::table(table, bc), c(v0), air);
    s.step_m = c(step);
    f64::from(s.at_distance(c(range)).unwrap().position_m.y) / range * 1e3
}

fn main() {
    println!("load                       step   f64 error   f32 error  (mil)");
    for (name, table, bc, v0, range) in [
        ("G7 0.300 823 m/s  1000 m", &G7, 0.300, 823.0, 1000.0),
        ("G7 0.300 823 m/s  1600 m", &G7, 0.300, 823.0, 1600.0),
        ("G1 0.250 990 m/s   800 m", &G1, 0.250, 990.0, 800.0),
        ("G1 0.130 380 m/s   300 m", &G1, 0.130, 380.0, 300.0),
    ] {
        let exact = drop::<f64>(table, bc, v0, range, 0.02);
        for step in [1.0, 2.0, 5.0, 10.0, 20.0] {
            println!(
                "{name}  {step:5}  {:10.1e}  {:10.1e}",
                drop::<f64>(table, bc, v0, range, step) - exact,
                drop::<f32>(table, bc, v0, range, step) - exact
            );
        }
    }
}
