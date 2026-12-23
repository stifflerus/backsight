// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading problem files and presets, and merging them with the command line.
//!
//! Every file adds facts. A fact given twice across files is an error; one
//! given with `--set` replaces what the files say; `--free` removes one, so
//! that it becomes an unknown. Observations are lists, and files add to them.
use crate::units::{self, Dim, Value};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use toml::Spanned;

/// Where a fact came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    File { path: String, line: usize },
    Preset(&'static str),
    Set,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::File { path, line } => write!(f, "{path}:{line}"),
            Source::Preset(name) => write!(f, "@{name}"),
            Source::Set => f.write_str("--set"),
        }
    }
}

/// A fact that can be given once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    SightHeight,
    Zero,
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

pub const KEYS: [Key; 20] = [
    Key::SightHeight,
    Key::Zero,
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
            Key::Zero => "rifle.zero",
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
            Key::SightHeight | Key::Zero | Key::Altitude | Key::Step => Kind::Number(Dim::Length),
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

    /// Whether the solver can find it: only those can be `--free`.
    fn solvable(self) -> bool {
        !matches!(
            self,
            Key::Zero | Key::Drag | Key::Mass | Key::Altitude | Key::Step | Key::MaxTime
        )
    }

    /// Whether an uncertainty is meaningful on it.
    fn takes_sigma(self) -> bool {
        self.solvable() && !matches!(self, Key::WindSpeed | Key::WindFrom)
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
    Direction(f64),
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
}

impl Observed {
    pub fn name(self) -> &'static str {
        match self {
            Observed::Elevation => "elevation",
            Observed::Windage => "windage",
            Observed::Height => "height",
            Observed::Right => "right",
            Observed::Velocity => "velocity",
            Observed::Time => "time",
            Observed::Energy => "energy",
        }
    }

    fn dim(self) -> Dim {
        match self {
            Observed::Elevation | Observed::Windage => Dim::Angle,
            Observed::Height | Observed::Right => Dim::Length,
            Observed::Velocity => Dim::Speed,
            Observed::Time => Dim::Time,
            Observed::Energy => Dim::Energy,
        }
    }
}

/// Where along the trajectory an observation was made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    DistanceM(f64),
    TimeS(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ObservationIn {
    pub at: At,
    pub observed: Observed,
    pub value: Value,
    pub source: Source,
}

/// Everything known, after merging.
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub given: BTreeMap<Key, Entry>,
    pub observations: Vec<ObservationIn>,
    /// What the command line changed, for the report.
    pub notes: Vec<String>,
}

type V = Option<Spanned<toml::Value>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileIn {
    rifle: Option<RifleIn>,
    load: Option<LoadIn>,
    shot: Option<ShotIn>,
    weather: Option<WeatherIn>,
    wind: Option<WindIn>,
    settings: Option<SettingsIn>,
    observe: Option<Vec<ObserveIn>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RifleIn {
    sight_height: V,
    zero: V,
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
struct ShotIn {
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
}

/// A built-in preset: name, what it means, and its contents.
pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub text: &'static str,
}

pub static PRESETS: &[Preset] = &[
    Preset {
        name: "level",
        about: "a level shot: look angle 0",
        text: "[shot]\nlook_angle = \"0 deg\"\n",
    },
    Preset {
        name: "calm",
        about: "no wind",
        text: "[wind]\nfrom_right = \"0 mph\"\nhead = \"0 mph\"\n",
    },
    Preset {
        name: "icao",
        about: "ICAO standard atmosphere at sea level; most G7 BCs refer to it",
        text: "[weather]\ntemperature = \"15 C\"\nstation_pressure = \"1013.25 hPa\"\nhumidity = \"0 %\"\n",
    },
    Preset {
        name: "metro",
        about: "Army Standard Metro; many G1 BCs refer to it",
        text: "[weather]\ntemperature = \"59 F\"\nstation_pressure = \"29.53 inHg\"\nhumidity = \"78 %\"\n",
    },
    Preset {
        name: "stp",
        about: "IUPAC standard temperature and pressure (a general reference, not a \
                shooting one); gives no humidity",
        text: "[weather]\ntemperature = \"0 C\"\nstation_pressure = \"100 kPa\"\n",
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
        let hint = if matches!(key, Key::WindSpeed | Key::WindFrom) {
            " (give an uncertain wind as wind.from_right and wind.head)"
        } else {
            ""
        };
        return Err(format!(
            "\"{text}\": {} cannot have an uncertainty{hint}",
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
        add!(Key::Zero, r.zero);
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
                "{source}: {} should be a string like \"100 yd\"",
                key.path()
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
            .ok_or_else(|| format!("{source}: observe.at should be a string like \"600 yd\""))?;
        let (dim, at) = units::parse_any(&at_text, &[Dim::Length, Dim::Time])
            .map_err(|e| format!("{source}: observe.at: {e}"))?;
        if at.sigma.is_some() {
            return Err(format!("{source}: observe.at cannot have an uncertainty"));
        }
        let at = match dim {
            Dim::Length => At::DistanceM(at.si),
            _ => At::TimeS(at.si),
        };
        let measures = [
            (Observed::Elevation, &block.elevation),
            (Observed::Windage, &block.windage),
            (Observed::Height, &block.height),
            (Observed::Right, &block.right),
            (Observed::Velocity, &block.velocity),
            (Observed::Time, &block.time),
            (Observed::Energy, &block.energy),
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
                observations.push(ObservationIn {
                    at,
                    observed,
                    value,
                    source,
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

/// Reads a problem file, or a preset if `name` starts with `@`.
fn read(name: &str) -> Result<Contents, String> {
    if let Some(preset) = name.strip_prefix('@') {
        let p = PRESETS.iter().find(|p| p.name == preset).ok_or_else(|| {
            let names: Vec<_> = PRESETS.iter().map(|p| format!("@{}", p.name)).collect();
            format!("unknown preset @{preset} (there are {})", names.join(", "))
        })?;
        let name = p.name;
        return read_contents(p.text, &move |_| Source::Preset(name), &format!("@{name}"));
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
pub fn polar_wind(given: &BTreeMap<Key, Entry>) -> Result<(f64, f64), String> {
    match (given.get(&Key::WindSpeed), given.get(&Key::WindFrom)) {
        (Some(s), Some(d)) => match d.value {
            Parsed::Direction(dir) => Ok((s.number().si, dir)),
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

/// Reads every source and applies the command line.
pub fn gather(names: &[String], set: &[String], free: &[String]) -> Result<Spec, String> {
    let mut spec = Spec::default();
    for name in names {
        let contents = read(name)?;
        for entry in contents.entries {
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
        }
        spec.observations.extend(contents.observations);
    }

    let mut overridden = Vec::new();
    for item in set {
        let (path, text) = item.split_once('=').ok_or_else(|| {
            format!("--set {item}: write it as key=value, like load.bc=\"0.3 lb/in2\"")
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

    for path in free {
        let path = path.trim();
        let keys: Vec<Key> = match path {
            "wind" => vec![
                Key::WindSpeed,
                Key::WindFrom,
                Key::WindFromRight,
                Key::WindHead,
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
        if keys.iter().any(|k| overridden.contains(k)) {
            return Err(format!("{path} is both --set and --free"));
        }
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
    Ok(spec)
}

fn path_and_value(key: Key, text: &str) -> String {
    format!("{} = \"{}\"", key.path(), text.trim())
}

fn unknown_key(path: &str) -> String {
    let all: Vec<_> = KEYS.iter().map(|k| k.path()).collect();
    format!("unknown key {path}; the keys are: {}", all.join(", "))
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
        assert!(matches!(c.observations[0].at, At::DistanceM(d) if (d - 548.64).abs() < 1e-9));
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
        assert!(contents("[wind]\nspeed = \"5 mph +- 1\"\n").is_err());
    }

    #[test]
    fn every_preset_reads() {
        for p in PRESETS {
            read(&format!("@{}", p.name)).unwrap();
        }
        assert!(read("@nowhere").is_err());
    }
}
