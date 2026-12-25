// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading problem files and presets, and merging them with the command line.
//!
//! Every file adds facts. A fact given twice across files is an error; one
//! given with `--set` replaces what the files say; `--free` removes one, so
//! that it becomes an unknown. Observations are lists, and files add to them.
use crate::units::{self, Dim, Value};
use backsight_core::Direction;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use toml::Spanned;

/// Where a fact came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    File {
        path: String,
        line: usize,
    },
    Preset(&'static str),
    Set,
    /// A command-line option or a command's recipe, such as `--observe` or `mpbr`.
    Flag(String),
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::File { path, line } => write!(f, "{path}:{line}"),
            Source::Preset(name) => write!(f, "@{name}"),
            Source::Set => f.write_str("--set"),
            Source::Flag(name) => f.write_str(name),
        }
    }
}

/// A fact that can be given once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    SightHeight,
    Elevation,
    Azimuth,
    Drag,
    Bc,
    Velocity,
    Mass,
    LookAngle,
    Temperature,
    StationPressure,
    SeaLevelPressure,
    Altitude,
    Humidity,
    WindSpeed,
    WindFrom,
    WindFromRight,
    WindHead,
    Step,
    MaxTime,
}

/// What kind of value a key takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number(Dim),
    Drag,
    Direction,
}

pub const KEYS: [Key; 19] = [
    Key::SightHeight,
    Key::Elevation,
    Key::Azimuth,
    Key::Drag,
    Key::Bc,
    Key::Velocity,
    Key::Mass,
    Key::LookAngle,
    Key::Temperature,
    Key::StationPressure,
    Key::SeaLevelPressure,
    Key::Altitude,
    Key::Humidity,
    Key::WindSpeed,
    Key::WindFrom,
    Key::WindFromRight,
    Key::WindHead,
    Key::Step,
    Key::MaxTime,
];

impl Key {
    pub fn path(self) -> &'static str {
        match self {
            Key::SightHeight => "rifle.sight_height",
            Key::Elevation => "rifle.elevation",
            Key::Azimuth => "rifle.azimuth",
            Key::Drag => "load.drag",
            Key::Bc => "load.bc",
            Key::Velocity => "load.velocity",
            Key::Mass => "load.mass",
            Key::LookAngle => "shot.look_angle",
            Key::Temperature => "weather.temperature",
            Key::StationPressure => "weather.station_pressure",
            Key::SeaLevelPressure => "weather.sea_level_pressure",
            Key::Altitude => "weather.altitude",
            Key::Humidity => "weather.humidity",
            Key::WindSpeed => "wind.speed",
            Key::WindFrom => "wind.from",
            Key::WindFromRight => "wind.from_right",
            Key::WindHead => "wind.head",
            Key::Step => "settings.step",
            Key::MaxTime => "settings.max_time",
        }
    }

    pub fn from_path(path: &str) -> Option<Key> {
        KEYS.into_iter().find(|k| k.path() == path)
    }

    pub fn kind(self) -> Kind {
        match self {
            Key::SightHeight | Key::Altitude | Key::Step => Kind::Number(Dim::Length),
            Key::Elevation | Key::Azimuth | Key::LookAngle => Kind::Number(Dim::Angle),
            Key::Drag => Kind::Drag,
            Key::Bc => Kind::Number(Dim::Bc),
            Key::Velocity | Key::WindSpeed | Key::WindFromRight | Key::WindHead => {
                Kind::Number(Dim::Speed)
            }
            Key::Mass => Kind::Number(Dim::Mass),
            Key::Temperature => Kind::Number(Dim::Temperature),
            Key::StationPressure | Key::SeaLevelPressure => Kind::Number(Dim::Pressure),
            Key::Humidity => Kind::Number(Dim::Fraction),
            Key::WindFrom => Kind::Direction,
            Key::MaxTime => Kind::Number(Dim::Time),
        }
    }

    /// A value for it, as written: for examples in hints.
    pub fn sample(self) -> &'static str {
        match self.kind() {
            Kind::Number(dim) => dim.sample(),
            Kind::Drag => "G7",
            Kind::Direction => "3 o'clock",
        }
    }

    /// Whether the solver can find it: only those can be `--free`.
    pub fn solvable(self) -> bool {
        !matches!(self, Key::Drag | Key::Step | Key::MaxTime)
    }

    /// Whether an uncertainty is meaningful on it.
    fn takes_sigma(self) -> bool {
        !matches!(self, Key::Step | Key::MaxTime)
    }
}

/// A drag model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragModel {
    G1,
    G7,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Parsed {
    Number(Value),
    Drag(DragModel),
    Direction(Value),
}

/// One fact, as written and as understood.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Key,
    pub text: String,
    pub value: Parsed,
    pub source: Source,
}

impl Entry {
    pub fn number(&self) -> Value {
        match self.value {
            Parsed::Number(v) => v,
            _ => unreachable!("{:?} is not a number", self.key),
        }
    }
}

/// What an observation measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Elevation,
    Windage,
    Height,
    Right,
    Velocity,
    Time,
    Energy,
    Distance,
    Mach,
}

impl Observed {
    pub const ALL: [Observed; 9] = [
        Observed::Elevation,
        Observed::Windage,
        Observed::Height,
        Observed::Right,
        Observed::Velocity,
        Observed::Time,
        Observed::Energy,
        Observed::Distance,
        Observed::Mach,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Observed::Elevation => "elevation",
            Observed::Windage => "windage",
            Observed::Height => "height",
            Observed::Right => "right",
            Observed::Velocity => "velocity",
            Observed::Time => "time",
            Observed::Energy => "energy",
            Observed::Distance => "distance",
            Observed::Mach => "mach",
        }
    }

    pub fn from_name(name: &str) -> Option<Observed> {
        OBSERVED
            .into_iter()
            .find(|o| o.name().eq_ignore_ascii_case(name))
    }

    pub fn dim(self) -> Dim {
        match self {
            Observed::Elevation | Observed::Windage => Dim::Angle,
            Observed::Height | Observed::Right => Dim::Length,
            Observed::Velocity => Dim::Speed,
            Observed::Time => Dim::Time,
            Observed::Energy => Dim::Energy,
            Observed::Distance => Dim::Length,
            Observed::Mach => Dim::Number,
        }
    }
}

pub const OBSERVED: [Observed; 9] = [
    Observed::Elevation,
    Observed::Windage,
    Observed::Height,
    Observed::Right,
    Observed::Velocity,
    Observed::Time,
    Observed::Energy,
    Observed::Distance,
    Observed::Mach,
];

/// Where a measure passes through a value: `energy 1000 ft-lb`,
/// `height=1in falling`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Condition {
    pub observed: Observed,
    /// The value, in SI.
    pub value: f64,
    /// The unit it was written in, or "" for a plain number.
    pub unit: &'static str,
    /// Rising, falling, or either way.
    pub direction: Direction,
}

impl Condition {
    /// Reads `MEASURE[ ][=][ ]VALUE [rising|falling]`. None if it does not
    /// start with the name of a measure.
    pub fn parse(text: &str) -> Option<Result<Condition, String>> {
        let t = text.trim();
        let name_end = t
            .find(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
            .unwrap_or(t.len());
        let observed = Observed::from_name(&t[..name_end].to_lowercase())?;
        Some(Self::parse_rest(observed, &t[name_end..], text))
    }

    fn parse_rest(observed: Observed, rest: &str, text: &str) -> Result<Condition, String> {
        let mut rest = rest.trim();
        rest = rest.strip_prefix('=').unwrap_or(rest).trim();
        let mut direction = Direction::Either;
        let lower = rest.to_lowercase();
        for (word, d) in [
            (" rising", Direction::Rising),
            (" falling", Direction::Falling),
        ] {
            if lower.ends_with(word) {
                rest = rest[..rest.len() - word.len()].trim();
                direction = d;
            }
        }
        if rest.is_empty() {
            return Err(format!(
                "\"{}\": give the value {} passes through, like \"energy 1000ft-lb\"",
                text.trim(),
                observed.name()
            ));
        }
        let v =
            units::parse(rest, observed.dim()).map_err(|e| format!("\"{}\": {e}", text.trim()))?;
        if v.sigma.is_some() {
            return Err(format!(
                "\"{}\": a value to pass through cannot be uncertain",
                text.trim()
            ));
        }
        let unit = units::unit_of(rest).unwrap_or("");
        Ok(Condition {
            observed,
            value: v.si,
            unit,
            direction,
        })
    }
}

/// Where along the trajectory an observation was made, or a question asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// A distance, and the unit it was written in.
    DistanceM(f64, &'static str),
    /// A time, and the unit it was written in.
    TimeS(f64, &'static str),
    /// The highest point above the line of sight.
    Highest,
    /// The highest point above the ground.
    Apex,
    /// Rising through the line of sight.
    NearZero,
    /// Falling through the line of sight.
    FarZero,
    /// Slowing through a Mach number.
    Mach(f64),
    /// Rising to a height relative to the sight, in metres, and the unit it
    /// was written in.
    RisingTo(f64, &'static str),
    /// Falling to a height relative to the sight, in metres, and the unit it
    /// was written in.
    FallingTo(f64, &'static str),
    /// Where a measure passes through a value.
    Crossing(Condition),
}

/// What `at` accepts besides a distance or a time.
pub const AT_NAMES: &str = "a distance or a time, like 600yd or 0.5s\n  \
                            an event: highest, apex, near zero, far zero, transonic, subsonic\n  \
                            or a condition: mach 1.5, rising to -4in, falling to -4in\n  \
                            or where a measure passes a value, like energy 1000ft-lb";

impl At {
    /// Reads a point on the trajectory: `"600 yd"`, `"0.8 s"`, `"far zero"`,
    /// `"mach 1.2"`, `"falling to -4 in"`.
    pub fn parse(text: &str) -> Result<At, String> {
        let t = text.trim().to_lowercase();
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let at = match t.as_str() {
            "highest" | "highest point" | "max ordinate" => At::Highest,
            "apex" => At::Apex,
            "near zero" => At::NearZero,
            "far zero" => At::FarZero,
            "transonic" => At::Mach(1.2),
            "subsonic" => At::Mach(1.0),
            _ => {
                if let Some(m) = t.strip_prefix("mach ")
                    && !m.ends_with(" rising")
                    && !m.ends_with(" falling")
                {
                    let m: f64 = m
                        .trim()
                        .parse()
                        .map_err(|_| format!("\"{text}\": the Mach number is not a number"))?;
                    if !(m > 0.0 && m.is_finite()) {
                        return Err(format!("\"{text}\": the Mach number must be above 0"));
                    }
                    return Ok(At::Mach(m));
                }
                // "mach=1.5", "energy 1000 ft-lb", "height 1in falling".
                if let Some(c) = Condition::parse(&t) {
                    return Ok(At::Crossing(c?));
                }
                for (prefix, rising) in [("rising to ", true), ("falling to ", false)] {
                    if let Some(h) = t.strip_prefix(prefix) {
                        let v =
                            units::parse(h, Dim::Length).map_err(|e| format!("\"{text}\": {e}"))?;
                        if v.sigma.is_some() {
                            return Err(format!("\"{text}\": a height here cannot be uncertain"));
                        }
                        let unit = units::unit_of(h).unwrap_or("m");
                        return Ok(if rising {
                            At::RisingTo(v.si, unit)
                        } else {
                            At::FallingTo(v.si, unit)
                        });
                    }
                }
                let (dim, v) = units::parse_any(&t, &[Dim::Length, Dim::Time]).map_err(|_| {
                    format!(
                        "\"{}\" is not a point on the trajectory\n  give {AT_NAMES}",
                        text.trim()
                    )
                })?;
                if v.sigma.is_some() {
                    return Err(format!(
                        "\"{}\": where cannot have an uncertainty",
                        text.trim()
                    ));
                }
                if v.si < 0.0 {
                    return Err(format!("\"{}\": this is behind the muzzle", text.trim()));
                }
                let unit = units::unit_of(&t).unwrap_or("m");
                match dim {
                    Dim::Length => At::DistanceM(v.si, unit),
                    _ => At::TimeS(v.si, unit),
                }
            }
        };
        Ok(at)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ObservationIn {
    pub at: At,
    pub observed: Observed,
    pub value: Value,
    /// The whole observation as written: `velocity 2600fps at 100yd`.
    pub text: String,
    pub source: Source,
    /// Which shot it was made in: 0 for the first.
    pub shot: usize,
    /// The name of that shot, empty for the first. A line may name a shot
    /// declared after it, so the number is found once every line is in.
    pub shot_name: String,
}

/// A shot after the first, sharing its inputs except those it changes:
/// `"moved changes rifle.elevation rifle.azimuth"`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShotIn {
    pub name: String,
    pub changes: Vec<Key>,
    pub source: Source,
}

impl ShotIn {
    /// Reads `"NAME changes KEY [KEY...]"`.
    pub fn parse(text: &str, source: Source) -> Result<ShotIn, String> {
        let usage = || {
            format!(
                "--shot \"{text}\": write a shot as NAME changes KEY [KEY...], like \
                 \"moved changes rifle.elevation\""
            )
        };
        let mut words = text.split_whitespace();
        let name = words.next().ok_or_else(usage)?;
        if !is_shot_name(name) || words.next() != Some("changes") {
            return Err(usage());
        }
        let mut changes = Vec::new();
        for path in words {
            let key = Key::from_path(path).ok_or_else(|| unknown_key(path))?;
            if changes.contains(&key) {
                return Err(format!("--shot \"{text}\": {path} is named twice"));
            }
            changes.push(key);
        }
        if changes.is_empty() {
            return Err(usage());
        }
        Ok(ShotIn {
            name: name.to_string(),
            changes,
            source,
        })
    }
}

/// Whether a word can name a shot: a letter, then letters, digits, `_`
/// or `-`.
fn is_shot_name(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Splits `"NAME: rest"` into the shot's name and the rest. Text without
/// such a prefix is about the first shot.
pub fn split_shot(text: &str) -> (Option<&str>, &str) {
    match text.split_once(':') {
        Some((name, rest)) if is_shot_name(name.trim()) => (Some(name.trim()), rest.trim()),
        _ => (None, text),
    }
}

/// Everything known, after merging.
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub given: BTreeMap<Key, Entry>,
    pub observations: Vec<ObservationIn>,
    /// The shots after the first, numbered from 1 in this order.
    pub shots: Vec<ShotIn>,
    /// What the command line changed, for the report.
    pub notes: Vec<String>,
    /// Questions asked in files or with `--fact "? ..."`, and where.
    pub asks: Vec<(String, Source)>,
}

type V = Option<Spanned<toml::Value>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileIn {
    rifle: Option<RifleIn>,
    load: Option<LoadIn>,
    shot: Option<ShotTable>,
    weather: Option<WeatherIn>,
    wind: Option<WindIn>,
    settings: Option<SettingsIn>,
    observe: Option<Vec<ObserveIn>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RifleIn {
    sight_height: V,
    elevation: V,
    azimuth: V,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadIn {
    drag: V,
    bc: V,
    velocity: V,
    mass: V,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShotTable {
    look_angle: V,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeatherIn {
    temperature: V,
    station_pressure: V,
    sea_level_pressure: V,
    altitude: V,
    humidity: V,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindIn {
    speed: V,
    from: V,
    from_right: V,
    head: V,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsIn {
    step: V,
    max_time: V,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObserveIn {
    at: Spanned<toml::Value>,
    elevation: V,
    windage: V,
    height: V,
    right: V,
    velocity: V,
    time: V,
    energy: V,
    distance: V,
    mach: V,
}

/// A built-in preset: name, what it means, and its contents.
pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub text: &'static str,
    /// Other presets this one is made of, in place of text of its own.
    pub includes: &'static [&'static str],
}

impl Preset {
    /// The preset's contents, with any included presets' put together.
    pub fn contents(&self) -> String {
        let mut text = self.text.to_string();
        for name in self.includes {
            let p = PRESETS
                .iter()
                .find(|p| p.name == *name)
                .expect("included preset exists");
            text += &p.contents();
        }
        text
    }
}

pub static PRESETS: &[Preset] = &[
    Preset {
        name: "level",
        about: "a level shot: look angle 0",
        text: "[shot]\nlook_angle = \"0 deg +-0\"\n",
        includes: &[],
    },
    Preset {
        name: "calm",
        about: "no wind",
        text: "[wind]\nfrom_right = \"0 mph +-0\"\nhead = \"0 mph +-0\"\n",
        includes: &[],
    },
    Preset {
        name: "icao",
        about: "ICAO standard atmosphere at sea level; most G7 BCs refer to it",
        text: "[weather]\ntemperature = \"15 C +-0\"\nstation_pressure = \"1013.25 hPa +-0\"\nhumidity = \"0 % +-0\"\n",
        includes: &[],
    },
    Preset {
        name: "metro",
        about: "Army Standard Metro; many G1 BCs refer to it",
        text: "[weather]\ntemperature = \"59 F +-0\"\nstation_pressure = \"29.53 inHg +-0\"\nhumidity = \"78 % +-0\"\n",
        includes: &[],
    },
    Preset {
        name: "stp",
        about: "IUPAC standard temperature and pressure, not a shooting one; no humidity",
        text: "[weather]\ntemperature = \"0 C +-0\"\nstation_pressure = \"100 kPa +-0\"\n",
        includes: &[],
    },
    Preset {
        name: "std",
        about: "standard conditions: a level shot, no wind, the ICAO atmosphere",
        text: "",
        includes: &["level", "calm", "icao"],
    },
];

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

/// The text of a value, which should be a string; a bare number is passed on
/// so that the unit check can explain what is missing.
fn value_text(v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(s) => Some(s.clone()),
        toml::Value::Integer(i) => Some(i.to_string()),
        toml::Value::Float(f) => Some(f.to_string()),
        _ => None,
    }
}

/// Parses the text for a key.
pub fn parse_value(key: Key, text: &str) -> Result<Parsed, String> {
    let parsed = match key.kind() {
        Kind::Number(dim) => Parsed::Number(units::parse(text, dim)?),
        Kind::Direction => Parsed::Direction(units::parse_direction(text)?),
        Kind::Drag => match text.trim().to_uppercase().as_str() {
            "G1" => Parsed::Drag(DragModel::G1),
            "G7" => Parsed::Drag(DragModel::G7),
            _ => return Err(format!("\"{text}\": the drag model must be G1 or G7")),
        },
    };
    if let Parsed::Number(v) = parsed
        && v.sigma.is_some()
        && !key.takes_sigma()
    {
        return Err(format!(
            "\"{text}\": {} cannot have an uncertainty",
            key.path()
        ));
    }
    Ok(parsed)
}

/// What one file or preset says.
#[derive(Debug)]
struct Contents {
    entries: Vec<Entry>,
    observations: Vec<ObservationIn>,
}

fn read_contents(
    text: &str,
    origin: &dyn Fn(usize) -> Source,
    name: &str,
) -> Result<Contents, String> {
    let file: FileIn = toml::from_str(text).map_err(|e| format!("{name}: {e}"))?;
    let mut raw: Vec<(Key, &Spanned<toml::Value>)> = Vec::new();
    macro_rules! add {
        ($key:expr, $v:expr) => {
            if let Some(v) = &$v {
                raw.push(($key, v));
            }
        };
    }
    if let Some(r) = &file.rifle {
        add!(Key::SightHeight, r.sight_height);
        add!(Key::Elevation, r.elevation);
        add!(Key::Azimuth, r.azimuth);
    }
    if let Some(l) = &file.load {
        add!(Key::Drag, l.drag);
        add!(Key::Bc, l.bc);
        add!(Key::Velocity, l.velocity);
        add!(Key::Mass, l.mass);
    }
    if let Some(s) = &file.shot {
        add!(Key::LookAngle, s.look_angle);
    }
    if let Some(w) = &file.weather {
        add!(Key::Temperature, w.temperature);
        add!(Key::StationPressure, w.station_pressure);
        add!(Key::SeaLevelPressure, w.sea_level_pressure);
        add!(Key::Altitude, w.altitude);
        add!(Key::Humidity, w.humidity);
    }
    if let Some(w) = &file.wind {
        add!(Key::WindSpeed, w.speed);
        add!(Key::WindFrom, w.from);
        add!(Key::WindFromRight, w.from_right);
        add!(Key::WindHead, w.head);
    }
    if let Some(s) = &file.settings {
        add!(Key::Step, s.step);
        add!(Key::MaxTime, s.max_time);
    }

    let at_line = |v: &Spanned<toml::Value>| origin(line_of(text, v.span().start));
    let mut entries = Vec::new();
    for (key, v) in raw {
        let source = at_line(v);
        let text = value_text(v.get_ref()).ok_or_else(|| {
            format!(
                "{source}: {} should be a string like \"{}\"",
                key.path(),
                key.sample()
            )
        })?;
        let value =
            parse_value(key, &text).map_err(|e| format!("{source}: {}: {e}", key.path()))?;
        entries.push(Entry {
            key,
            text,
            value,
            source,
        });
    }

    let mut observations = Vec::new();
    for block in file.observe.iter().flatten() {
        let source = at_line(&block.at);
        let at_text = value_text(block.at.get_ref())
            .ok_or_else(|| format!("{source}: observe.at should be a string like \"600yd\""))?;
        let at = At::parse(&at_text).map_err(|e| format!("{source}: observe.at: {e}"))?;
        let measures = [
            (Observed::Elevation, &block.elevation),
            (Observed::Windage, &block.windage),
            (Observed::Height, &block.height),
            (Observed::Right, &block.right),
            (Observed::Velocity, &block.velocity),
            (Observed::Time, &block.time),
            (Observed::Energy, &block.energy),
            (Observed::Distance, &block.distance),
            (Observed::Mach, &block.mach),
        ];
        let before = observations.len();
        for (observed, v) in measures {
            if let Some(v) = v {
                let source = at_line(v);
                let what = format!("observe.{}", observed.name());
                let text = value_text(v.get_ref())
                    .ok_or_else(|| format!("{source}: {what} should be a string"))?;
                let value = units::parse(&text, observed.dim())
                    .map_err(|e| format!("{source}: {what}: {e}"))?;
                check_observation(observed, at).map_err(|e| format!("{source}: {e}"))?;
                observations.push(ObservationIn {
                    at,
                    observed,
                    value,
                    text: format!("{} {} at {}", observed.name(), text.trim(), at_text.trim()),
                    source,
                    shot: 0,
                    shot_name: String::new(),
                });
            }
        }
        if observations.len() == before {
            return Err(format!("{source}: this observation block observes nothing"));
        }
    }
    Ok(Contents {
        entries,
        observations,
    })
}

/// Refuses an observation that says nothing, such as the distance at a distance.
fn check_observation(observed: Observed, at: At) -> Result<(), String> {
    match (observed, at) {
        (Observed::Distance, At::DistanceM(..)) => {
            Err("a distance at a distance says nothing".into())
        }
        (Observed::Time, At::TimeS(..)) => Err("a time at a time says nothing".into()),
        (Observed::Mach, At::Mach(_)) => Err("a Mach number at a Mach number says nothing".into()),
        (o, At::Crossing(c)) if c.observed == o => Err(format!(
            "a {} where the {} passes a value says nothing",
            o.name(),
            o.name()
        )),
        _ => Ok(()),
    }
}

/// Reads an observation from the command line: `"height 4 in at highest"`,
/// `"elevation 3.9 mil +- 0.1 at 600 yd"`.
pub fn parse_observation(text: &str, source: Source) -> Result<ObservationIn, String> {
    let usage = || {
        format!(
            "\"{text}\": write an observation as MEASURE VALUE at WHERE, like \
             \"elevation 3.9mil at 600yd\""
        )
    };
    let (what, at) = split_at_word(text).ok_or_else(usage)?;
    let (name, value) = what
        .trim()
        .split_once(char::is_whitespace)
        .ok_or_else(usage)?;
    let observed = Observed::from_name(name).ok_or_else(|| {
        let names: Vec<_> = OBSERVED.iter().map(|o| o.name()).collect();
        format!(
            "\"{text}\": unknown measure \"{name}\"; the measures are {}",
            names.join(", ")
        )
    })?;
    let value = units::parse(value, observed.dim()).map_err(|e| format!("\"{text}\": {e}"))?;
    let at = At::parse(at)?;
    check_observation(observed, at).map_err(|e| format!("\"{text}\": {e}"))?;
    Ok(ObservationIn {
        at,
        observed,
        value,
        text: text.trim().to_string(),
        source,
        shot: 0,
        shot_name: String::new(),
    })
}

/// An observation from its parts, as a fact line gives them: the measure,
/// its value and the place, and the line as written.
pub fn observation(
    measure: &str,
    value: &str,
    place: &str,
    written: &str,
    source: Source,
) -> Result<ObservationIn, String> {
    let err = |e: String| format!("{source}: \"{written}\": {e}");
    let observed = Observed::from_name(measure).ok_or_else(|| {
        let names: Vec<_> = OBSERVED.iter().map(|o| o.name()).collect();
        err(format!(
            "unknown measure \"{measure}\"; the measures are {}",
            names.join(", ")
        ))
    })?;
    let value = units::parse(value, observed.dim()).map_err(err)?;
    let at = At::parse(place).map_err(err)?;
    check_observation(observed, at).map_err(err)?;
    Ok(ObservationIn {
        at,
        observed,
        value,
        text: written.to_string(),
        source,
        shot: 0,
        shot_name: String::new(),
    })
}

/// Whether a file holds fact lines rather than TOML.
fn is_facts_file(name: &str) -> bool {
    !name.starts_with('@') && !name.to_ascii_lowercase().ends_with(".toml")
}

/// Adds a fact about a key. Two facts about one key, or the same thing
/// given two ways, are refused.
pub fn add(spec: &mut Spec, entry: Entry) -> Result<(), String> {
    if let Some(old) = spec.given.get(&entry.key) {
        return Err(format!(
            "{} is given twice:\n  {}\n  {}",
            entry.key.path(),
            describe(old),
            describe(&entry)
        ));
    }
    if let Some(rival) = rivals(entry.key).iter().find_map(|r| spec.given.get(r)) {
        return Err(format!(
            "the same thing is given two ways:\n  {}\n  {}",
            describe(rival),
            describe(&entry)
        ));
    }
    spec.given.insert(entry.key, entry);
    Ok(())
}

/// Puts a fact about a key in place of whatever was said about it, or
/// about the same thing in another way.
pub fn replace(spec: &mut Spec, entry: Entry) -> Result<(), String> {
    let key = entry.key;
    if matches!(key, Key::WindFromRight | Key::WindHead) {
        split_polar_wind(&mut spec.given)?;
    }
    for k in std::iter::once(key).chain(rivals(key).iter().copied()) {
        if let Some(old) = spec.given.remove(&k) {
            spec.notes.push(format!(
                "replaced {} (was {})",
                path_and_value(key, &entry.text),
                describe(&old)
            ));
        }
    }
    spec.given.insert(key, entry);
    Ok(())
}

/// The keys a name covers: one key, with any that give the same thing
/// another way, or every part of `wind` or `weather`.
fn keys_of(spec: &mut Spec, path: &str) -> Result<Vec<Key>, String> {
    Ok(match path {
        "wind" => vec![
            Key::WindSpeed,
            Key::WindFrom,
            Key::WindFromRight,
            Key::WindHead,
        ],
        // Every part of the weather the solver can find; not the altitude,
        // which only places a sea-level pressure.
        "weather" => vec![
            Key::Temperature,
            Key::StationPressure,
            Key::SeaLevelPressure,
            Key::Humidity,
        ],
        _ => {
            let key = Key::from_path(path).ok_or_else(|| unknown_key(path))?;
            if matches!(key, Key::WindFromRight | Key::WindHead) {
                split_polar_wind(&mut spec.given)?;
            }
            std::iter::once(key)
                .chain(rivals(key).iter().copied())
                .collect()
        }
    })
}

/// Removes every fact about a key, or about `wind` or `weather`, so that
/// what the solver can find becomes unknown.
pub fn drop_keys(spec: &mut Spec, path: &str) -> Result<(), String> {
    let mut removed = false;
    for k in keys_of(spec, path)? {
        if let Some(old) = spec.given.remove(&k) {
            spec.notes
                .push(format!("dropped {path} (was {})", describe(&old)));
            removed = true;
        }
    }
    if !removed {
        spec.notes
            .push(format!("{path} was not given, so there is nothing to drop"));
    }
    Ok(())
}

/// Numbers the shots that observations name, now that every shot is
/// declared.
fn name_shots(spec: &mut Spec) -> Result<(), String> {
    let names: Vec<String> = spec.shots.iter().map(|s| s.name.clone()).collect();
    for o in &mut spec.observations {
        if o.shot_name.is_empty() {
            continue;
        }
        o.shot = 1 + names
            .iter()
            .position(|n| *n == o.shot_name)
            .ok_or_else(|| {
                format!(
                    "{}: \"{}\": there is no shot named {}; declare one with \
                 \"shot {} changes KEY\"",
                    o.source, o.text, o.shot_name, o.shot_name
                )
            })?;
    }
    Ok(())
}

/// Reads a problem file, or a preset if `name` starts with `@`.
fn read(name: &str) -> Result<Contents, String> {
    if let Some(preset) = name.strip_prefix('@') {
        let p = PRESETS
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(preset))
            .ok_or_else(|| {
                let names: Vec<_> = PRESETS.iter().map(|p| format!("@{}", p.name)).collect();
                format!(
                    "unknown preset @{preset}\n  the presets are {}",
                    names.join(", ")
                )
            })?;
        let name = p.name;
        return read_contents(
            &p.contents(),
            &move |_| Source::Preset(name),
            &format!("@{name}"),
        );
    }
    let text = std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"))?;
    let path = name.to_string();
    read_contents(
        &text,
        &move |line| Source::File {
            path: path.clone(),
            line,
        },
        name,
    )
}

/// Keys that describe the same thing in another way.
fn rivals(key: Key) -> &'static [Key] {
    match key {
        Key::StationPressure => &[Key::SeaLevelPressure],
        Key::SeaLevelPressure => &[Key::StationPressure],
        Key::WindSpeed | Key::WindFrom => &[Key::WindFromRight, Key::WindHead],
        Key::WindFromRight | Key::WindHead => &[Key::WindSpeed, Key::WindFrom],
        _ => &[],
    }
}

/// Rewrites a wind given by speed and direction as its two parts, so that
/// one part can be replaced or freed.
fn split_polar_wind(given: &mut BTreeMap<Key, Entry>) -> Result<(), String> {
    if !given.contains_key(&Key::WindSpeed) && !given.contains_key(&Key::WindFrom) {
        return Ok(());
    }
    let (speed, direction) = polar_wind(given)?;
    let (speed, direction) = (speed.si, direction.si);
    let source = given[&Key::WindSpeed].source.clone();
    let text = format!(
        "{} from {}",
        given[&Key::WindSpeed].text,
        given[&Key::WindFrom].text
    );
    given.remove(&Key::WindSpeed);
    given.remove(&Key::WindFrom);
    for (key, si) in [
        (Key::WindFromRight, speed * direction.sin()),
        (Key::WindHead, speed * direction.cos()),
    ] {
        given.insert(
            key,
            Entry {
                key,
                text: text.clone(),
                value: Parsed::Number(Value { si, sigma: None }),
                source: source.clone(),
            },
        );
    }
    Ok(())
}

/// Speed (m/s) and direction (rad) of a wind given that way.
pub fn polar_wind(given: &BTreeMap<Key, Entry>) -> Result<(Value, Value), String> {
    match (given.get(&Key::WindSpeed), given.get(&Key::WindFrom)) {
        (Some(s), Some(d)) => match d.value {
            Parsed::Direction(dir) => Ok((s.number(), dir)),
            _ => unreachable!(),
        },
        (Some(s), None) => Err(format!("{}: wind.speed needs wind.from", s.source)),
        (None, Some(d)) => Err(format!("{}: wind.from needs wind.speed", d.source)),
        (None, None) => Err("no wind given".into()),
    }
}

fn describe(e: &Entry) -> String {
    format!("{} = \"{}\" ({})", e.key.path(), e.text, e.source)
}

/// What the command line asks for, besides the files.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub set: Vec<String>,
    pub free: Vec<String>,
    /// The entries of `free` that a command added, not the user. A command
    /// frees what it finds, so a `--set` of the same key is a value to free
    /// like one from a file, not a clash.
    pub freed_by_command: Vec<String>,
    pub drop: Vec<String>,
    /// Observations, each with what gave it: `--observe` or a command.
    pub observe: Vec<(String, String)>,
    /// Shots after the first, each with what gave it: `--shot` or a
    /// command.
    pub shots: Vec<(String, String)>,
    /// Fact lines, each with what gave it: `--fact` or a command.
    pub facts: Vec<(String, String)>,
}

/// Reads every source and applies the command line.
pub fn gather(names: &[String], changes: &Changes) -> Result<Spec, String> {
    let Changes {
        set,
        free,
        freed_by_command,
        drop,
        observe,
        shots,
        facts,
    } = changes;
    let mut spec = Spec::default();
    for name in names {
        if is_facts_file(name) {
            let text = std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"))?;
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            for (i, line) in text.lines().enumerate() {
                let source = Source::File {
                    path: name.clone(),
                    line: i + 1,
                };
                crate::facts::apply(&mut spec, line, source)?;
            }
            continue;
        }
        let contents = read(name)?;
        for entry in contents.entries {
            add(&mut spec, entry)?;
        }
        spec.observations.extend(contents.observations);
    }
    for (text, from) in facts {
        crate::facts::apply(&mut spec, text, Source::Flag(from.clone()))?;
    }

    let mut overridden = Vec::new();
    for item in set {
        let (path, text) = item.split_once('=').ok_or_else(|| {
            format!("--set {item}: write it as key=value, like load.bc=0.3lb/in2")
        })?;
        let path = path.trim();
        let key = Key::from_path(path).ok_or_else(|| unknown_key(path))?;
        if overridden.contains(&key) {
            return Err(format!("--set gives {path} twice"));
        }
        overridden.push(key);
        let value = parse_value(key, text).map_err(|e| format!("--set {path}: {e}"))?;
        if matches!(key, Key::WindFromRight | Key::WindHead) {
            split_polar_wind(&mut spec.given)?;
        }
        for k in std::iter::once(key).chain(rivals(key).iter().copied()) {
            if let Some(old) = spec.given.remove(&k) {
                spec.notes.push(format!(
                    "overridden  {} (was {})",
                    path_and_value(key, text),
                    describe(&old)
                ));
            }
        }
        spec.given.insert(
            key,
            Entry {
                key,
                text: text.trim().to_string(),
                value,
                source: Source::Set,
            },
        );
    }

    let mut freed = Vec::new();
    for path in free {
        let path = path.trim();
        let keys: Vec<Key> = match path {
            "wind" => vec![
                Key::WindSpeed,
                Key::WindFrom,
                Key::WindFromRight,
                Key::WindHead,
            ],
            // Every part of the weather the solver can find; not the altitude,
            // which only places a sea-level pressure.
            "weather" => vec![
                Key::Temperature,
                Key::StationPressure,
                Key::SeaLevelPressure,
                Key::Humidity,
            ],
            "weather.pressure" => vec![Key::StationPressure, Key::SeaLevelPressure],
            _ => {
                let key = Key::from_path(path).ok_or_else(|| unknown_key(path))?;
                if !key.solvable() {
                    return Err(format!(
                        "--free {path}: this is not something the solver can find"
                    ));
                }
                if matches!(key, Key::WindSpeed | Key::WindFrom) {
                    return Err(format!(
                        "--free {path}: free wind.from_right, wind.head, or all of wind"
                    ));
                }
                if matches!(key, Key::WindFromRight | Key::WindHead) {
                    split_polar_wind(&mut spec.given)?;
                }
                std::iter::once(key)
                    .chain(rivals(key).iter().copied())
                    .collect()
            }
        };
        if !freed_by_command.iter().any(|f| f.trim() == path)
            && keys.iter().any(|k| overridden.contains(k))
        {
            return Err(format!("{path} is both --set and --free"));
        }
        freed.extend(keys.iter().copied());
        let mut removed = false;
        for k in keys {
            if let Some(old) = spec.given.remove(&k) {
                spec.notes
                    .push(format!("freed       {path} (was {})", describe(&old)));
                removed = true;
            }
        }
        if !removed {
            spec.notes.push(format!(
                "note        {path} was not given, so it is already unknown"
            ));
        }
    }

    for path in drop {
        let path = path.trim();
        let key = Key::from_path(path).ok_or_else(|| unknown_key(path))?;
        if overridden.contains(&key) {
            return Err(format!("{path} is both --set and --drop"));
        }
        if freed.contains(&key) {
            return Err(format!("{path} is both --free and --drop"));
        }
        match spec.given.remove(&key) {
            Some(old) => spec
                .notes
                .push(format!("dropped     {path} (was {})", describe(&old))),
            None => spec.notes.push(format!(
                "note        {path} was not given, so there is nothing to drop"
            )),
        }
    }

    for (text, from) in shots {
        let shot = ShotIn::parse(text, Source::Flag(from.clone()))?;
        if spec.shots.iter().any(|s| s.name == shot.name) {
            return Err(format!("--shot: there are two shots named {}", shot.name));
        }
        spec.shots.push(shot);
    }

    for (text, from) in observe {
        let (name, rest) = split_shot(text);
        let shot = spec.shot_index(name, text)?;
        let mut o = parse_observation(rest, Source::Flag(from.clone()))?;
        o.shot = shot;
        o.shot_name = name.unwrap_or_default().to_string();
        o.text = text.trim().to_string();
        spec.observations.push(o);
    }
    name_shots(&mut spec)?;
    Ok(spec)
}

impl Spec {
    /// The number of the shot a prefix names: 0, the first, if none.
    pub fn shot_index(&self, name: Option<&str>, text: &str) -> Result<usize, String> {
        let Some(name) = name else { return Ok(0) };
        match self.shots.iter().position(|s| s.name == name) {
            Some(i) => Ok(i + 1),
            None => Err(format!(
                "\"{}\": there is no shot named {name}; name one with --shot \
                 \"{name} changes KEY\"",
                text.trim()
            )),
        }
    }
}

fn path_and_value(key: Key, text: &str) -> String {
    format!("{} = \"{}\"", key.path(), text.trim())
}

/// Splits `"WHAT at WHERE"` at the word "at", in any case.
pub fn split_at_word(text: &str) -> Option<(&str, &str)> {
    let i = text.to_ascii_lowercase().find(" at ")?;
    Some((&text[..i], &text[i + 4..]))
}

/// Lists the keys a table at a time, one table to a line.
fn unknown_key(path: &str) -> String {
    let mut tables: Vec<(&str, Vec<&str>)> = Vec::new();
    for k in KEYS {
        let (table, name) = k.path().split_once('.').unwrap_or(("", k.path()));
        match tables.last_mut() {
            Some((t, names)) if *t == table => names.push(name),
            _ => tables.push((table, vec![name])),
        }
    }
    let mut out = format!("unknown key {path}; the keys are");
    for (table, names) in tables {
        out += &format!("\n  {table}: {}", names.join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(text: &str) -> Result<Contents, String> {
        read_contents(
            text,
            &|line| Source::File {
                path: "t.toml".into(),
                line,
            },
            "t.toml",
        )
    }

    #[test]
    fn reads_values_with_lines() {
        let c = contents("[load]\ndrag = \"G7\"\nbc = 0.315\n\n[[observe]]\nat = \"600 yd\"\nelevation = \"3.9 mil +- 0.1\"\n").unwrap();
        assert_eq!(c.entries.len(), 2);
        assert_eq!(
            c.entries[1].source,
            Source::File {
                path: "t.toml".into(),
                line: 3
            }
        );
        assert_eq!(c.observations.len(), 1);
        assert!(
            matches!(c.observations[0].at, At::DistanceM(d, "yd") if (d - 548.64).abs() < 1e-9)
        );
    }

    #[test]
    fn rejects_mistakes() {
        assert!(
            contents("[load]\nvelocity = 2710\n")
                .unwrap_err()
                .contains("t.toml:2")
        );
        assert!(
            contents("[load]\nbcc = \"0.3\"\n")
                .unwrap_err()
                .contains("unknown field")
        );
        assert!(
            contents("[[observe]]\nat = \"600 yd\"\n")
                .unwrap_err()
                .contains("observes nothing")
        );
        assert!(contents("[load]\nmass = \"140 gr\"\n[rifle]\nzero = \"100 yd +- 1\"\n").is_err());
    }

    #[test]
    fn points_on_the_trajectory() {
        assert_eq!(At::parse("far zero").unwrap(), At::FarZero);
        assert_eq!(At::parse(" Near  Zero ").unwrap(), At::NearZero);
        assert_eq!(At::parse("highest point").unwrap(), At::Highest);
        assert_eq!(At::parse("transonic").unwrap(), At::Mach(1.2));
        assert_eq!(At::parse("mach 1.5").unwrap(), At::Mach(1.5));
        assert!(
            matches!(At::parse("falling to -4 in").unwrap(), At::FallingTo(h, "in") if (h + 0.1016).abs() < 1e-12)
        );
        assert!(matches!(At::parse("0.8 s").unwrap(), At::TimeS(t, "s") if t == 0.8));
        assert!(At::parse("mach fast").is_err());
        assert!(At::parse("falling to -4").unwrap_err().contains("no unit"));
        assert!(At::parse("600 yd +- 1").is_err());
        let o = parse_observation("elevation 3.9 mil +- 0.1 at 600 yd", Source::Set).unwrap();
        assert_eq!(o.observed, Observed::Elevation);
        assert!(parse_observation("elevation 3.9 mil", Source::Set).is_err());
        assert!(parse_observation("speed 3 fps at 1 yd", Source::Set).is_err());
        let energy = |text: &str| match At::parse(text).unwrap() {
            At::Crossing(c) => c,
            at => panic!("{at:?}"),
        };
        for text in [
            "energy 1000ft-lb",
            "energy=1000 ft-lb",
            "Energy = 1000ft-lb",
        ] {
            let c = energy(text);
            assert_eq!(
                (c.observed, c.unit, c.direction),
                (Observed::Energy, "ft-lb", Direction::Either)
            );
            assert!((c.value - 1_355.817_948).abs() < 1e-6);
        }
        assert_eq!(energy("height 1in falling").direction, Direction::Falling);
        assert_eq!(energy("mach=1.5 rising").value, 1.5);
        assert!(At::parse("energy").unwrap_err().contains("give the value"));
        assert!(At::parse("energy 1000").unwrap_err().contains("no unit"));
        assert!(At::parse("energy 1000ft-lb+-5").is_err());
        assert!(parse_observation("energy 900ft-lb at energy 1000ft-lb", Source::Set).is_err());
    }

    #[test]
    fn every_preset_reads() {
        for p in PRESETS {
            read(&format!("@{}", p.name)).unwrap();
        }
        assert!(read("@nowhere").is_err());
    }

    #[test]
    fn std_is_level_calm_icao() {
        let whole = read("@std").unwrap();
        let mut parts = Vec::new();
        for name in ["@level", "@calm", "@icao"] {
            parts.extend(read(name).unwrap().entries);
        }
        // The same facts, in whatever order the tables are read.
        let values = |e: &[Entry]| {
            let mut v: Vec<_> = e
                .iter()
                .map(|e| (e.key, format!("{:?}", e.value)))
                .collect();
            v.sort();
            v
        };
        assert_eq!(values(&whole.entries), values(&parts));
        assert!(
            whole
                .entries
                .iter()
                .all(|e| e.source == Source::Preset("std"))
        );
    }

    fn with(files: &[&str], set: &[&str], free: &[&str], drop: &[&str]) -> Result<Spec, String> {
        let names: Vec<String> = files.iter().map(|s| s.to_string()).collect();
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        gather(
            &names,
            &Changes {
                set: list(set),
                free: list(free),
                drop: list(drop),
                ..Default::default()
            },
        )
    }

    #[test]
    fn groups_cases_and_clashes() {
        // Presets ignore case, as units do.
        assert!(read("@STD").is_ok() && read("@Icao").is_ok());
        // --free weather frees every part of it the solver can find.
        let spec = with(&["@std"], &[], &["weather"], &[]).unwrap();
        for key in [Key::Temperature, Key::StationPressure, Key::Humidity] {
            assert!(!spec.given.contains_key(&key), "{key:?}");
        }
        // Freeing and dropping the same key clash, as setting and dropping do.
        let e = with(
            &["@std"],
            &[],
            &["weather.temperature"],
            &["weather.temperature"],
        );
        assert_eq!(
            e.unwrap_err(),
            "weather.temperature is both --free and --drop"
        );
        let e = with(&["@std"], &[], &["weather"], &["weather.humidity"]);
        assert_eq!(e.unwrap_err(), "weather.humidity is both --free and --drop");
        // "at" in any case, but not inside a word.
        assert_eq!(
            split_at_word("DISTANCE YD AT FAR ZERO"),
            Some(("DISTANCE YD", "FAR ZERO"))
        );
        assert_eq!(
            split_at_word("height at at highest"),
            Some(("height", "at highest"))
        );
        assert_eq!(split_at_word("velocity attack"), None);
        // Hints use the no-space style.
        let e = with(&[], &["load.bc"], &[], &[]).unwrap_err();
        assert!(e.ends_with("like load.bc=0.3lb/in2"), "{e}");
        assert!(AT_NAMES.contains("rising to -4in, falling to -4in"));
        assert!(AT_NAMES.ends_with("like energy 1000ft-lb"));
        assert_eq!(Key::Drag.sample(), "G7");
    }
}
