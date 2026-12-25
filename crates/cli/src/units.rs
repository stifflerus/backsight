// SPDX-License-Identifier: GPL-3.0-or-later
//! Values with units: `"2710 fps"`, `"0.315 lb/in2 +- 3%"`, `"41 F"`.
//!
//! Every value with a dimension must say its unit, except a ballistic
//! coefficient, which is always published in lb/in² and may be bare.

/// What a value measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dim {
    Length,
    Speed,
    Angle,
    Temperature,
    Pressure,
    Mass,
    Bc,
    Fraction,
    Time,
    Energy,
    /// A plain number with no unit, such as a Mach number.
    Number,
}

impl Dim {
    pub fn name(self) -> &'static str {
        match self {
            Dim::Length => "length",
            Dim::Speed => "speed",
            Dim::Angle => "angle",
            Dim::Temperature => "temperature",
            Dim::Pressure => "pressure",
            Dim::Mass => "mass",
            Dim::Bc => "ballistic coefficient",
            Dim::Fraction => "fraction",
            Dim::Time => "time",
            Dim::Energy => "energy",
            Dim::Number => "number",
        }
    }

    /// The name with "a" or "an" before it.
    pub fn a_name(self) -> String {
        let name = self.name();
        let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
            "an"
        } else {
            "a"
        };
        format!("{article} {name}")
    }

    /// A value of this dimension, as it is written: for examples in hints.
    pub fn sample(self) -> &'static str {
        match self {
            Dim::Length => "100yd",
            Dim::Speed => "2710fps",
            Dim::Angle => "1.5mil",
            Dim::Temperature => "59F",
            Dim::Pressure => "29.92inHg",
            Dim::Mass => "140gr",
            Dim::Bc => "0.315lb/in2",
            Dim::Fraction => "50%",
            Dim::Time => "30s",
            Dim::Energy => "1500ft-lb",
            Dim::Number => "1.2",
        }
    }

    /// Units to suggest when one is missing.
    fn example(self) -> &'static str {
        match self {
            Dim::Length => "yd, m, in, cm",
            Dim::Speed => "fps, m/s, mph",
            Dim::Angle => "mil, moa, deg",
            Dim::Temperature => "F, C, K",
            Dim::Pressure => "inHg, hPa, mbar, mmHg",
            Dim::Mass => "gr, g",
            Dim::Bc => "lb/in2, kg/m2",
            Dim::Fraction => "%",
            Dim::Time => "s, ms",
            Dim::Energy => "ft-lb, J",
            Dim::Number => "no unit",
        }
    }
}

struct Unit {
    names: &'static [&'static str],
    dim: Dim,
    /// SI value = written value × scale + offset.
    scale: f64,
    offset: f64,
}

const fn unit(names: &'static [&'static str], dim: Dim, scale: f64) -> Unit {
    Unit {
        names,
        dim,
        scale,
        offset: 0.0,
    }
}

const PI: f64 = std::f64::consts::PI;

static UNITS: &[Unit] = &[
    unit(
        &["m", "metre", "metres", "meter", "meters"],
        Dim::Length,
        1.0,
    ),
    unit(&["cm"], Dim::Length, 0.01),
    unit(&["mm"], Dim::Length, 0.001),
    unit(&["km"], Dim::Length, 1000.0),
    unit(&["yd", "yds", "yard", "yards"], Dim::Length, 0.9144),
    unit(&["ft", "foot", "feet"], Dim::Length, 0.3048),
    unit(&["in", "inch", "inches"], Dim::Length, 0.0254),
    unit(&["m/s", "mps"], Dim::Speed, 1.0),
    unit(&["fps", "ft/s"], Dim::Speed, 0.3048),
    unit(&["mph"], Dim::Speed, 0.44704),
    unit(&["km/h", "kph"], Dim::Speed, 1.0 / 3.6),
    unit(&["kn", "kt", "knot", "knots"], Dim::Speed, 1852.0 / 3600.0),
    unit(&["mil", "mils", "mrad"], Dim::Angle, 1e-3),
    unit(&["moa"], Dim::Angle, PI / 10_800.0),
    unit(&["deg", "degree", "degrees", "°"], Dim::Angle, PI / 180.0),
    unit(&["rad"], Dim::Angle, 1.0),
    Unit {
        names: &["c", "°c", "degc"],
        dim: Dim::Temperature,
        scale: 1.0,
        offset: 273.15,
    },
    Unit {
        names: &["f", "°f", "degf"],
        dim: Dim::Temperature,
        scale: 1.0 / 1.8,
        offset: 459.67 / 1.8,
    },
    unit(&["k"], Dim::Temperature, 1.0),
    unit(&["pa"], Dim::Pressure, 1.0),
    unit(&["hpa", "mbar", "mb"], Dim::Pressure, 100.0),
    unit(&["kpa"], Dim::Pressure, 1000.0),
    unit(&["inhg"], Dim::Pressure, 3386.389),
    unit(&["mmhg"], Dim::Pressure, 133.322_387),
    unit(&["psi"], Dim::Pressure, 6894.757),
    unit(&["gr", "grain", "grains"], Dim::Mass, 6.479_891e-5),
    unit(&["g", "gram", "grams"], Dim::Mass, 1e-3),
    unit(&["kg"], Dim::Mass, 1.0),
    unit(&["lb/in2", "lb/in^2", "lb/in²"], Dim::Bc, 703.069_58),
    unit(&["kg/m2", "kg/m^2", "kg/m²"], Dim::Bc, 1.0),
    unit(&["%"], Dim::Fraction, 0.01),
    unit(&["s", "sec"], Dim::Time, 1.0),
    unit(&["ms"], Dim::Time, 1e-3),
    unit(&["j"], Dim::Energy, 1.0),
    unit(
        &["ft-lb", "ft-lbs", "ftlb", "ft·lb"],
        Dim::Energy,
        1.355_817_948,
    ),
];

fn find(name: &str) -> Option<&'static Unit> {
    let name = name.to_lowercase();
    UNITS.iter().find(|u| u.names.contains(&name.as_str()))
}

/// Converts an SI value to a named unit, for display.
pub fn to_unit(si: f64, name: &str) -> f64 {
    // A plain number, such as a Mach number, has no unit.
    if name.is_empty() {
        return si;
    }
    let u = find(name).unwrap_or_else(|| panic!("unknown display unit {name}"));
    (si - u.offset) / u.scale
}

/// Converts a difference (such as an uncertainty) in SI to a named unit.
pub fn to_unit_difference(si: f64, name: &str) -> f64 {
    si / find(name).map_or(1.0, |u| u.scale)
}

/// A parsed value in SI, with its 1σ uncertainty if one was given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub si: f64,
    pub sigma: Option<f64>,
}

/// Splits `"2710 fps"` or `"2710fps"` into the number and the unit text.
pub fn number_and_unit(text: &str) -> Result<(f64, &str), String> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let digit_at = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let mut end = 0;
    if matches!(bytes.first(), Some(b'-' | b'+')) {
        end = 1;
    }
    while digit_at(end) || bytes.get(end) == Some(&b'.') {
        end += 1;
    }
    // An exponent, signed or not, but only when digits follow: "2e3", "3e-1"
    // and "4.8e+1mm" are numbers, while the "e" of a unit is left alone.
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'-' | b'+')));
        if digit_at(end + 1 + sign) {
            end += 1 + sign;
            while digit_at(end) {
                end += 1;
            }
        }
    }
    let number: f64 = text[..end]
        .parse()
        .map_err(|_| format!("\"{text}\" does not start with a number"))?;
    if !number.is_finite() {
        return Err(format!("\"{text}\" is not a finite number"));
    }
    Ok((number, text[end..].trim()))
}

/// The unit for `unit_text`, which must measure `dim`. Empty text is allowed
/// only where a value may be bare.
fn unit_for(unit_text: &str, dim: Dim, whole: &str) -> Result<Option<&'static Unit>, String> {
    if unit_text.is_empty() {
        return match dim {
            Dim::Bc | Dim::Number => Ok(None),
            // A bare 1 could be 1 % or all of it: never guess.
            // A bare humidity is a fraction, 0.78 for 78%. A bare number
            // above 1 is surely a percentage missing its sign: say so.
            Dim::Fraction => match number_and_unit(whole) {
                Ok((n, _)) if n > 1.0 => Err(format!(
                    "\"{whole}\": a bare humidity is a fraction from 0 to 1; \
                     did you mean {}%?",
                    plain(n)
                )),
                _ => Ok(None),
            },
            _ => Err(format!(
                "\"{whole}\" has no unit: {} needs one ({})",
                dim.a_name(),
                dim.example()
            )),
        };
    }
    match find(unit_text) {
        Some(u) if u.dim == dim => Ok(Some(u)),
        Some(u) => Err(format!(
            "\"{whole}\": {unit_text} is {}, but {} is needed ({})",
            u.dim.a_name(),
            dim.a_name(),
            dim.example()
        )),
        None => Err(format!(
            "\"{whole}\": unknown unit \"{unit_text}\"\n  for {}, try {}",
            dim.a_name(),
            dim.example()
        )),
    }
}

/// Checks that a unit on its own, such as the unit of a question, measures
/// `dim`.
pub fn check_unit(unit_text: &str, dim: Dim) -> Result<(), String> {
    match find(unit_text) {
        Some(u) if u.dim == dim => Ok(()),
        Some(u) => Err(format!(
            "{unit_text} is {}, but {} is needed ({})",
            u.dim.a_name(),
            dim.a_name(),
            dim.example()
        )),
        None => Err(format!(
            "unknown unit \"{unit_text}\"\n  for {}, try {}",
            dim.a_name(),
            dim.example()
        )),
    }
}

/// Parses a value of dimension `dim`, with an optional `+- σ` or `± σ`.
///
/// The uncertainty takes the value's unit if it has none of its own, and a
/// `%` uncertainty is relative to the value (except for fractions such as
/// humidity, where it is in percentage points).
pub fn parse(text: &str, dim: Dim) -> Result<Value, String> {
    let (main, spread) = match text.split_once("+-").or_else(|| text.split_once('±')) {
        Some((m, s)) => (m, Some(s)),
        None => (text, None),
    };
    let (number, unit_text) = number_and_unit(main)?;
    let unit = unit_for(unit_text, dim, text.trim())?;
    let si = match unit {
        Some(u) => number * u.scale + u.offset,
        None if dim == Dim::Bc => number * 703.069_58,
        None => number,
    };
    let sigma = match spread {
        None => None,
        Some(s) => {
            let (amount, sigma_unit) = number_and_unit(s)?;
            if amount < 0.0 {
                return Err(format!(
                    "\"{}\": the uncertainty cannot be negative (+-0 is exact)",
                    text.trim()
                ));
            }
            let scale = if sigma_unit == "%" && dim != Dim::Fraction {
                if dim == Dim::Temperature {
                    return Err(format!(
                        "\"{}\": give a temperature's uncertainty in degrees, not %",
                        text.trim()
                    ));
                }
                si.abs() * 0.01
            } else if sigma_unit.is_empty() {
                match unit {
                    Some(u) => u.scale,
                    None if dim == Dim::Bc => 703.069_58,
                    None => 1.0,
                }
            } else {
                unit_for(sigma_unit, dim, text.trim())?.map_or(1.0, |u| u.scale)
            };
            Some(amount * scale)
        }
    };
    Ok(Value { si, sigma })
}

/// Parses a value that may be any of several dimensions, telling which.
pub fn parse_any(text: &str, dims: &[Dim]) -> Result<(Dim, Value), String> {
    let (_, unit_text) = number_and_unit(text.split("+-").next().unwrap_or(text))?;
    let unit = find(unit_text);
    match unit.filter(|u| dims.contains(&u.dim)) {
        Some(u) => Ok((u.dim, parse(text, u.dim)?)),
        None => {
            let names: Vec<_> = dims.iter().map(|d| d.name()).collect();
            Err(format!(
                "\"{}\" should be a {} with a unit",
                text.trim(),
                names.join(" or ")
            ))
        }
    }
}

/// Parses a wind direction, by the clock (`"3 o'clock"` is from the right) or
/// as an angle clockwise from straight ahead (`"90 deg"`). Returns radians.
pub fn parse_direction(text: &str) -> Result<Value, String> {
    let (main, spread) = match text.split_once("+-").or_else(|| text.split_once('±')) {
        Some((m, s)) => (m, Some(s)),
        None => (text, None),
    };
    let t = main.trim().to_lowercase();
    for suffix in ["o'clock", "o’clock", "oclock"] {
        if let Some(hours) = t.strip_suffix(suffix) {
            let h: f64 = hours
                .trim()
                .parse()
                .map_err(|_| format!("\"{text}\": the hour is not a number"))?;
            if !(0.0..=12.0).contains(&h) {
                return Err(format!("\"{text}\": the hour must be from 0 to 12"));
            }
            // An uncertainty in hours, unless it has a unit of its own.
            let sigma = match spread {
                None => None,
                Some(s) => {
                    let (amount, unit) = number_and_unit(s)?;
                    if amount < 0.0 {
                        return Err(format!(
                            "\"{}\": the uncertainty cannot be negative (+-0 is exact)",
                            text.trim()
                        ));
                    }
                    let scale = match unit {
                        "" => PI / 6.0,
                        u => unit_for(u, Dim::Angle, text.trim())?.map_or(1.0, |u| u.scale),
                    };
                    Some(amount * scale)
                }
            };
            return Ok(Value {
                si: h * PI / 6.0,
                sigma,
            });
        }
    }
    parse(text, Dim::Angle)
        .map_err(|e| format!("{e}\n  or give a clock direction, like \"3 o'clock\""))
}

/// The unit a value is written in, by its usual name: `"650 YARDS"` is in
/// `"yd"`. None for a bare number.
pub fn unit_of(text: &str) -> Option<&'static str> {
    let main = text.split("+-").next().unwrap_or(text);
    let (_, unit) = number_and_unit(main.split('±').next().unwrap_or(main)).ok()?;
    find(unit).map(|u| u.names[0])
}

/// A number with as many decimals as it needs, up to six: 0.5, 600, 1.25.
pub fn plain(x: f64) -> String {
    let text = format!("{x:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.to_string()
    }
}

/// A value as given, formatted for a heading: the number written out plainly
/// and the unit's short name after a space, so `"650yd"` is `"650 yd"`,
/// `"1e6yd"` is `"1000000 yd"` and `"650 yards+-5"` is `"650 yd ±5"`. Text
/// that is not a number and a unit is shown as it is.
pub fn shown(text: &str) -> String {
    let text = text.trim();
    let (main, spread) = match text.split_once("+-").or_else(|| text.split_once('±')) {
        Some((main, spread)) => (main, Some(spread)),
        None => (text, None),
    };
    let one = |part: &str| match number_and_unit(part) {
        Ok((number, "")) => Some(plain(number)),
        Ok((number, unit)) => Some(format!(
            "{} {}",
            plain(number),
            find(unit).map_or(unit, |u| u.names[0])
        )),
        Err(_) => None,
    };
    let Some(mut out) = one(main) else {
        return text.to_string();
    };
    if let Some(spread) = spread {
        match one(spread) {
            Some(s) => out += &format!(" ±{s}"),
            None => return text.to_string(),
        }
    }
    out
}

/// Parses a range of distances, `"100yd..1000yd"`, and a step, `"100yd"`.
/// A unit given once in the range applies to its other end, so
/// `"100..1000yd"` works too; the step, an option of its own, needs its own
/// unit, as every other distance option does. Without a step, the range is
/// cut in tenths. Returns (start, end, step) in metres.
pub fn parse_range(range: &str, step: Option<&str>) -> Result<(f64, f64, f64), String> {
    if range.contains("step") {
        return Err(format!(
            "--range \"{range}\": give the step on its own\n  for example --range 100yd..1000yd --step 100yd"
        ));
    }
    let malformed = || format!("--range \"{range}\": write a range like 100yd..1000yd");
    let (start, end) = range.split_once("..").ok_or_else(malformed)?;
    // "100...300yd" would otherwise read as 100 to .300 yd.
    if end.trim_start().starts_with('.') || end.contains("..") {
        return Err(malformed());
    }
    let step = match step {
        Some(s) => Some(parse(s, Dim::Length).map_err(|e| format!("--step: {e}"))?),
        None => None,
    };
    if step.is_some_and(|s| s.sigma.is_some()) {
        return Err("--step cannot have an uncertainty".into());
    }
    let parts = vec![start, end];
    let mut shared = None;
    for p in &parts {
        let (_, u) = number_and_unit(p)?;
        if !u.is_empty() {
            shared = Some(u);
        }
    }
    let shared = shared.ok_or_else(|| format!("--range \"{range}\" has no unit"))?;
    let mut out = Vec::new();
    for p in parts {
        let (n, u) = number_and_unit(p)?;
        let u = if u.is_empty() { shared } else { u };
        out.push(parse(&format!("{n}{u}"), Dim::Length)?.si);
    }
    let (a, b) = (out[0], out[1]);
    let s = match step {
        Some(s) => s.si,
        None if b > a => (b - a) / 10.0,
        None => 1.0,
    };
    if a < 0.0 {
        return Err(format!(
            "--range \"{range}\": the range cannot start behind the muzzle"
        ));
    }
    if b < a {
        return Err(format!(
            "--range \"{range}\": the range must run upward, like 100yd..1000yd"
        ));
    }
    if s <= 0.0 {
        return Err(format!("--range \"{range}\": the step must be above zero"));
    }
    Ok((a, b, s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} vs {b}");
    }

    #[test]
    fn values_and_uncertainties() {
        close(parse("2710 fps", Dim::Speed).unwrap().si, 826.008);
        close(parse("2710fps", Dim::Speed).unwrap().si, 826.008);
        close(parse("41 F", Dim::Temperature).unwrap().si, 278.15);
        close(parse("-5 °C", Dim::Temperature).unwrap().si, 268.15);
        let v = parse("2710 fps +- 15", Dim::Speed).unwrap();
        close(v.sigma.unwrap(), 15.0 * 0.3048);
        let v = parse("41 F ± 2", Dim::Temperature).unwrap();
        close(v.sigma.unwrap(), 2.0 / 1.8);
        let v = parse("0.315 lb/in2 +- 3%", Dim::Bc).unwrap();
        close(v.sigma.unwrap(), 0.03 * 0.315 * 703.069_58);
        close(parse("0.315", Dim::Bc).unwrap().si, 0.315 * 703.069_58);
        let h = parse("30 % +- 5 %", Dim::Fraction).unwrap();
        close(h.si, 0.3);
        close(h.sigma.unwrap(), 0.05);
        close(parse("1.5e3 m", Dim::Length).unwrap().si, 1500.0);
    }

    #[test]
    fn signed_exponents() {
        close(parse("3e-1", Dim::Bc).unwrap().si, 0.3 * 703.069_58);
        close(parse("4.8e-2m", Dim::Length).unwrap().si, 0.048);
        close(parse("4.8e+1mm", Dim::Length).unwrap().si, 0.048);
        close(parse("4.8E+1 mm", Dim::Length).unwrap().si, 0.048);
        close(parse("2.7e3fps", Dim::Speed).unwrap().si, 2700.0 * 0.3048);
        close(parse("-1e-1m", Dim::Length).unwrap().si, -0.1);
        let v = parse("1mil+-1e-9mil", Dim::Angle).unwrap();
        close(v.sigma.unwrap(), 1e-12);
        // An "e" not followed by digits stays part of the unit.
        assert!(
            parse("5e", Dim::Length)
                .unwrap_err()
                .contains("unknown unit \"e\"")
        );
        assert!(
            parse("5e-m", Dim::Length)
                .unwrap_err()
                .contains("unknown unit")
        );
    }

    #[test]
    fn a_bare_humidity_is_a_fraction_up_to_1() {
        // 0.78 and 78% are the same.
        close(parse("0.78", Dim::Fraction).unwrap().si, 0.78);
        close(parse("78%", Dim::Fraction).unwrap().si, 0.78);
        close(parse("1", Dim::Fraction).unwrap().si, 1.0);
        close(parse("0", Dim::Fraction).unwrap().si, 0.0);
        close(
            parse("0.5+-0.05", Dim::Fraction).unwrap().sigma.unwrap(),
            0.05,
        );
        // Above 1, a missing % sign is the likely mistake.
        let e = parse("50", Dim::Fraction).unwrap_err();
        assert_eq!(
            e,
            "\"50\": a bare humidity is a fraction from 0 to 1; did you mean 50%?"
        );
        assert!(
            parse("1.5", Dim::Fraction)
                .unwrap_err()
                .contains("did you mean 1.5%?")
        );
        close(parse("50%+-5", Dim::Fraction).unwrap().sigma.unwrap(), 0.05);
    }

    #[test]
    fn values_are_shown_plainly() {
        assert_eq!(shown("650yd"), "650 yd");
        assert_eq!(shown(" 650 yd "), "650 yd");
        assert_eq!(shown("1e6yd"), "1000000 yd");
        assert_eq!(shown("2.5E2 Yards"), "250 yd");
        assert_eq!(shown("0.50km"), "0.5 km");
        assert_eq!(shown("650yd+-5yd"), "650 yd ±5 yd");
        assert_eq!(shown("650yd±5"), "650 yd ±5");
        assert_eq!(shown("far"), "far");
    }

    #[test]
    fn mistakes_are_explained() {
        let e = parse("2710", Dim::Speed).unwrap_err();
        assert!(e.contains("has no unit") && e.contains("fps"), "{e}");
        let e = parse("100 mph", Dim::Length).unwrap_err();
        assert!(e.contains("is a speed"), "{e}");
        let e = parse("100 furlongs", Dim::Length).unwrap_err();
        assert!(e.contains("unknown unit"), "{e}");
        assert!(parse("41 F +- 5%", Dim::Temperature).is_err());
        assert!(parse("fast", Dim::Speed).is_err());
    }

    #[test]
    fn directions_and_ranges() {
        close(parse_direction("3 o'clock").unwrap().si, PI / 2.0);
        close(parse_direction("12 oclock").unwrap().si, 2.0 * PI);
        close(parse_direction("90 deg").unwrap().si, PI / 2.0);
        // An uncertainty on a clock is in hours, unless it has a unit.
        close(
            parse_direction("3 o'clock +- 1").unwrap().sigma.unwrap(),
            PI / 6.0,
        );
        close(
            parse_direction("3 o'clock +- 15deg")
                .unwrap()
                .sigma
                .unwrap(),
            PI / 12.0,
        );
        assert_eq!(parse_direction("3 o'clock +- 0").unwrap().sigma, Some(0.0));
        assert!(parse_direction("90 deg").unwrap().sigma.is_none());
        let (a, b, s) = parse_range("100..1000yd", Some("100yd")).unwrap();
        close(a, 91.44);
        close(b, 914.4);
        close(s, 91.44);
        let (a, b, s) = parse_range("100 m..300 m", None).unwrap();
        close(a, 100.0);
        close(b, 300.0);
        close(s, 20.0);
        close(parse_range("1km..2km", Some("50m")).unwrap().2, 50.0);
        assert!(parse_range("100..1000", None).is_err());
        assert!(
            parse_range("100yd..1000yd step 100yd", None)
                .unwrap_err()
                .contains("--step")
        );
        let (d, _) = parse_any("1.2 s", &[Dim::Length, Dim::Time]).unwrap();
        assert_eq!(d, Dim::Time);
    }

    #[test]
    fn words_and_hints_read_properly() {
        assert_eq!(Dim::Angle.a_name(), "an angle");
        assert_eq!(Dim::Energy.a_name(), "an energy");
        assert_eq!(Dim::Length.a_name(), "a length");
        let e = parse("1mil", Dim::Length).unwrap_err();
        assert!(e.contains("mil is an angle, but a length is needed"), "{e}");
        let e = parse("1", Dim::Energy).unwrap_err();
        assert!(e.contains("an energy needs one"), "{e}");
        assert_eq!(
            check_unit("mil", Dim::Length).unwrap_err(),
            "mil is an angle, but a length is needed (yd, m, in, cm)"
        );
        assert!(check_unit("YD", Dim::Length).is_ok());
        // Samples are written without a space and parse as their dimension.
        for dim in [
            Dim::Length,
            Dim::Speed,
            Dim::Angle,
            Dim::Temperature,
            Dim::Pressure,
        ] {
            assert!(!dim.sample().contains(' '));
            assert!(parse(dim.sample(), dim).is_ok(), "{}", dim.sample());
        }
    }

    #[test]
    fn range_mistakes_say_what_is_wrong() {
        let e = parse_range("100...300yd", None).unwrap_err();
        assert!(e.contains("write a range like"), "{e}");
        let e = parse_range("100..200..300yd", None).unwrap_err();
        assert!(e.contains("write a range like"), "{e}");
        let e = parse_range("-100..300yd", None).unwrap_err();
        assert!(e.contains("cannot start behind the muzzle"), "{e}");
        let e = parse_range("300..100yd", None).unwrap_err();
        assert!(e.contains("must run upward"), "{e}");
        // A decimal end is still fine.
        close(parse_range("0..0.5yd", None).unwrap().1, 0.4572);
    }

    #[test]
    fn a_bare_step_is_refused() {
        // The step is an option of its own and needs its own unit, though
        // one end of the range may borrow the other's.
        let e = parse_range("100..1000yd", Some("250")).unwrap_err();
        assert!(e.starts_with("--step:") && e.contains("has no unit"), "{e}");
        let e = parse_range("100..1000yd", Some("250mph")).unwrap_err();
        assert!(e.contains("is a speed"), "{e}");
        let e = parse_range("100..1000yd", Some("50yd+-1yd")).unwrap_err();
        assert!(e.contains("uncertainty"), "{e}");
        close(parse_range("100..1000yd", Some("50m")).unwrap().2, 50.0);
        close(parse_range("100..1000yd", Some("50yd")).unwrap().2, 45.72);
    }
}
