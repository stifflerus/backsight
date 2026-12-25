// SPDX-License-Identifier: GPL-3.0-or-later
//! The `backsight` command: small arms ballistics from what you know.
//!
//! Problem files describe a rifle, a load, the weather and what was observed.
//! Pass several and they are merged; anything not given is unknown, and the
//! solver works it out if the data allows.
//!
//! `solve` exposes everything: observations at any point of the trajectory
//! and questions about any point. The other commands are fixed recipes on top
//! of it, and `--explain` prints the `solve` command each one stands for.
mod ask;
mod build;
mod commands;
mod input;
mod invert;
mod report;
mod units;

use clap::{Args, Parser, Subcommand, ValueEnum};
use report::{Angle, Column, System, Units};
use std::io::{ErrorKind, Write};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "backsight",
    version,
    about = "Small arms exterior ballistics from what you know",
    after_help = "Files are TOML. Names starting with @ are presets: see `backsight presets`.\n\
                  Anything not given is unknown. Only `check` runs with unknowns left free.\n\
                  dope, zero, mpbr, events and fit are recipes on `solve`; --explain shows how."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what is given and unknown, and how many unknowns are free
    Check(Inputs),
    /// Find the unknowns and their uncertainties, and answer --ask questions
    Solve(SolveArgs),
    /// Print a range table
    Table(TableArgs),
    /// What to dial at one or more distances
    Dope(DopeArgs),
    /// Where the bullet crosses the line of sight, and what a new zero does
    Zero(ZeroArgs),
    /// Maximum point-blank range for a vital zone, and the zero for it
    Mpbr(MpbrArgs),
    /// Zero crossings, highest point, and where it turns transonic, subsonic
    Events(Recipe),
    /// Fit the BC or the muzzle velocity to observations
    Fit(FitArgs),
    /// List the built-in presets and what they give
    Presets,
}

#[derive(Args, Clone)]
pub struct Inputs {
    /// Problem files and @presets, merged; give each fact once
    #[arg(required = true, value_name = "FILE|@PRESET")]
    pub files: Vec<String>,
    /// Give or replace a fact, e.g. --set load.bc=0.30lb/in2
    #[arg(long = "set", value_name = "KEY=VALUE")]
    pub set: Vec<String>,
    /// Make a given fact unknown, e.g. --free load.bc (or --free wind)
    #[arg(long = "free", value_name = "KEY")]
    pub free: Vec<String>,
    /// Remove a fact or constraint, e.g. --drop rifle.zero.height
    #[arg(long = "drop", value_name = "KEY")]
    pub drop: Vec<String>,
    /// Add an observation, e.g. --observe "elevation 3.9mil at 600yd"
    #[arg(long = "observe", value_name = "MEASURE VALUE at WHERE")]
    pub observe: Vec<String>,
    /// Units for results: imperial or metric
    #[arg(long, value_enum, default_value_t = Units::Imperial, hide_possible_values = true)]
    pub units: Units,
    /// Angles to dial in: moa or mil [default: moa if imperial, else mil]
    #[arg(long, value_enum, hide_possible_values = true)]
    pub angle: Option<Angle>,
    /// Exit 3 if a fit misses a fact or is weak, or check finds free unknowns
    #[arg(long)]
    pub strict: bool,
}

impl Inputs {
    /// The units to show results in.
    pub fn system(&self) -> System {
        System::new(self.units, self.angle)
    }
}

/// Inputs for a command that is a recipe on `solve`.
#[derive(Args, Clone)]
pub struct Recipe {
    #[command(flatten)]
    pub inputs: Inputs,
    /// Print the equivalent `solve` command instead of running
    #[arg(long)]
    pub explain: bool,
}

#[derive(Args)]
struct SolveArgs {
    #[command(flatten)]
    inputs: Inputs,
    /// A question, e.g. --ask "distance yd at far zero"; repeat for more
    #[arg(long = "ask", value_name = "QUESTION")]
    ask: Vec<String>,
}

#[derive(Args)]
struct TableArgs {
    #[command(flatten)]
    inputs: Inputs,
    /// Distances, e.g. 100yd..1000yd [default: 100 to 1000, in yd or m]
    #[arg(long, value_name = "START..END", allow_hyphen_values = true)]
    range: Option<String>,
    /// Row spacing, e.g. 50yd [default: 100 yd or m, or a tenth of --range]
    #[arg(long, value_name = "DISTANCE")]
    step: Option<String>,
    /// A column and optional unit, e.g. --show "elevation moa"; repeatable
    #[arg(long = "show", value_name = "COLUMN [UNIT]")]
    show: Vec<String>,
    /// Write CSV, with an uncertainty column after each value
    #[arg(long)]
    csv: bool,
}

#[derive(Args)]
struct DopeArgs {
    #[command(flatten)]
    recipe: Recipe,
    /// A distance, e.g. --at 650yd; repeat for more
    #[arg(long = "at", required = true, value_name = "DISTANCE")]
    at: Vec<String>,
}

#[derive(Args)]
struct ZeroArgs {
    #[command(flatten)]
    recipe: Recipe,
    /// Also show the effect of moving the zero here, e.g. --move 200yd
    #[arg(long = "move", value_name = "DISTANCE")]
    to: Option<String>,
}

#[derive(Args)]
struct MpbrArgs {
    #[command(flatten)]
    recipe: Recipe,
    /// Height of the vital zone, e.g. --vital 8in
    #[arg(long, value_name = "HEIGHT")]
    vital: String,
}

#[derive(Clone, Copy, ValueEnum)]
enum Fitted {
    Bc,
    Velocity,
}

#[derive(Args)]
struct FitArgs {
    /// What to fit
    #[arg(value_enum)]
    what: Fitted,
    #[command(flatten)]
    recipe: Recipe,
}

fn presets() -> String {
    let mut out = String::new();
    for p in input::PRESETS {
        out.push_str(&format!("@{}  {}\n", p.name, p.about));
        if !p.includes.is_empty() {
            let names: Vec<_> = p.includes.iter().map(|n| format!("@{n}")).collect();
            out.push_str(&format!("    the same as {}\n", names.join(" ")));
            continue;
        }
        for line in p.text.lines().filter(|l| !l.starts_with('[')) {
            out.push_str(&format!("    {line}\n"));
        }
    }
    out
}

fn table(args: TableArgs) -> Result<String, String> {
    let system = args.inputs.system();
    let unit = system.distance();
    let range = match &args.range {
        Some(r) => units::parse_range(r, args.step.as_deref())?,
        None => units::parse_range(
            &format!("100{unit}..1000{unit}"),
            Some(args.step.as_deref().unwrap_or(&format!("100{unit}"))),
        )?,
    };
    commands::solved(&args.inputs, &commands::Plan::default(), |run| {
        let columns = if args.show.is_empty() {
            report::default_columns(system, run.built.mass_kg.is_some())
        } else {
            args.show
                .iter()
                .map(|c| Column::parse(c, system))
                .collect::<Result<Vec<_>, _>>()?
        };
        if run.built.mass_kg.is_none() && columns.iter().any(Column::needs_mass) {
            return Err("the energy column needs load.mass".into());
        }
        let (table, note) = report::table(system, run.solution, &columns, range, args.csv)?;
        if args.csv {
            // Beside the CSV, not in it, so that the CSV stays readable.
            if commands::fails_check(run.solution.status()) {
                eprintln!(
                    "warning: {}",
                    report::status_line(system, run.built, run.solution)
                );
            }
            if let Some(note) = note {
                eprintln!("note: {note}");
            }
            return Ok(table);
        }
        let mut out = report::table_summary(system, run.spec, run.built, run.solution) + &table;
        if let Some(note) = note {
            out += &format!("\n  {note}\n");
        }
        Ok(out)
    })
}

fn run(cli: Cli) -> Result<String, String> {
    match cli.command {
        Command::Presets => Ok(presets()),
        Command::Check(inputs) => {
            let changes = commands::changes(&inputs, &commands::Plan::default());
            let spec = input::gather(&inputs.files, &changes)?;
            let built = build::build_for_check(&spec)?;
            let analysis = built
                .problem()
                .analyse()
                .map_err(|e| report::no_answer(inputs.system(), &built, e))?;
            if inputs.strict && (analysis.free_count() > 0 || !built.drag_given) {
                commands::fail_check();
            }
            Ok(report::check(&spec, &built, &analysis))
        }
        Command::Solve(args) => {
            let plan = commands::Plan {
                asks: args.ask.clone(),
                ..Default::default()
            };
            let system = args.inputs.system();
            commands::solved(&args.inputs, &plan, |run| {
                Ok(report::solve(system, run.spec, run.built, run.solution)
                    + &report::answers(&run.answers))
            })
        }
        Command::Table(args) => table(args),
        Command::Dope(args) => commands::dope(&args.recipe, &args.at),
        Command::Zero(args) => commands::zero(&args.recipe, args.to.as_deref()),
        Command::Mpbr(args) => commands::mpbr(&args.recipe, &args.vital),
        Command::Events(recipe) => commands::events(&recipe),
        Command::Fit(args) => commands::fit(
            &args.recipe,
            match args.what {
                Fitted::Bc => input::Key::Bc,
                Fitted::Velocity => input::Key::Velocity,
            },
        ),
    }
}

/// Writes the output. A reader that stops early, as `head` or a pager does,
/// closes the pipe: that is not a failure, so the rest is quietly dropped.
fn emit(to: &mut impl Write, out: &str) -> std::io::Result<()> {
    match to.write_all(out.as_bytes()).and_then(|()| to.flush()) {
        Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
        done => done,
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(out) => match emit(&mut std::io::stdout().lock(), &out) {
            Ok(()) if commands::check_failed() => ExitCode::from(commands::FAILED_CHECK_STATUS),
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: writing the output: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes `room` bytes, then fails as a pipe or disk would.
    struct Closes {
        room: usize,
        kind: ErrorKind,
        got: Vec<u8>,
    }

    impl Write for Closes {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.got.len() >= self.room {
                return Err(self.kind.into());
            }
            let n = buf.len().min(self.room - self.got.len());
            self.got.extend_from_slice(&buf[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_closed_pipe_is_not_an_error() {
        let mut w = Closes {
            room: 5,
            kind: ErrorKind::BrokenPipe,
            got: Vec::new(),
        };
        assert!(emit(&mut w, "100 yd\n200 yd\n").is_ok());
        assert_eq!(w.got, b"100 y");
        let mut w = Closes {
            room: 5,
            kind: ErrorKind::StorageFull,
            got: Vec::new(),
        };
        assert_eq!(
            emit(&mut w, "100 yd\n").unwrap_err().kind(),
            ErrorKind::StorageFull
        );
        let mut all = Vec::new();
        emit(&mut all, "100 yd\n").unwrap();
        assert_eq!(all, b"100 yd\n");
    }
}
