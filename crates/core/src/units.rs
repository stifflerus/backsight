// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions between SI and the customary units used by shooters.
//!
//! `yards(x)` converts *from* yards to metres; `to_yards(x)` converts back.
use crate::Real;

macro_rules! linear_units {
    ($($from:ident, $to:ident, $factor:expr, $unit:literal, $si:literal;)*) => {$(
        #[doc = concat!("Converts ", $unit, " to ", $si, ".")]
        pub fn $from<R: Real>(value: R) -> R {
            value * R::from_f64($factor)
        }
        #[doc = concat!("Converts ", $si, " to ", $unit, ".")]
        pub fn $to<R: Real>(value: R) -> R {
            value / R::from_f64($factor)
        }
    )*};
}

linear_units! {
    yards, to_yards, 0.9144, "yards", "metres";
    feet, to_feet, 0.3048, "feet", "metres";
    inches, to_inches, 0.0254, "inches", "metres";
    feet_per_second, to_feet_per_second, 0.3048, "feet per second", "metres per second";
    miles_per_hour, to_miles_per_hour, 0.44704, "miles per hour", "metres per second";
    grains, to_grains, 6.479891e-5, "grains", "kilograms";
    foot_pounds, to_foot_pounds, 1.355_817_948_331_400_4, "foot-pounds", "joules";
    hectopascals, to_hectopascals, 100.0, "hectopascals (millibars)", "pascals";
    inches_mercury, to_inches_mercury, 3386.389, "inches of mercury", "pascals";
    mil, to_mil, 1e-3, "milliradians", "radians";
    moa, to_moa, core::f64::consts::PI / 10_800.0, "minutes of angle", "radians";
    degrees, to_degrees, core::f64::consts::PI / 180.0, "degrees", "radians";
}

/// Converts degrees Celsius to kelvin.
pub fn celsius<R: Real>(value: R) -> R {
    value + R::from_f64(273.15)
}
/// Converts kelvin to degrees Celsius.
pub fn to_celsius<R: Real>(value: R) -> R {
    value - R::from_f64(273.15)
}
/// Converts degrees Fahrenheit to kelvin.
pub fn fahrenheit<R: Real>(value: R) -> R {
    (value + R::from_f64(459.67)) / R::from_f64(1.8)
}
/// Converts kelvin to degrees Fahrenheit.
pub fn to_fahrenheit<R: Real>(value: R) -> R {
    value * R::from_f64(1.8) - R::from_f64(459.67)
}
/// Number of sight clicks in an angle, for a sight that moves `click_rad` per click.
pub fn to_clicks<R: Real>(angle_rad: R, click_rad: R) -> R {
    angle_rad / click_rad
}
