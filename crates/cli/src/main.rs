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
mod report;
mod units;

use clap::{Args, Parser, Subcommand, ValueEnum};
use report::{Column, System};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "backsight",
    version,
    about = "Small arms exterior ballistics from what you know",
    after_help = "Files are TOML. Names starting with @ are built-in presets; see `backsight presets`.\n\
                  Anything not given is unknown. `check` says what is free; the other commands need nothing free.\n\
                  dope, zero, mpbr, events and fit are recipes on `solve`: add --explain to see the solve command."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what is given, what is unknown, and how many unknowns the data leaves free
    Check(Inputs),
    /// Find the unknowns, with their uncertainties, and answer questions about the trajectory
    Solve(SolveArgs),
    /// Print a range table
    Table(TableArgs),
    /// What to dial at one or more distances
    Dope(DopeArgs),
    /// Where the trajectory crosses the line of sight, and what moving the zero does
    Zero(ZeroArgs),
    /// Maximum point-blank range for a vital zone, and the zero that gives it
    Mpbr(MpbrArgs),
    /// Zero crossings, the highest point, and where the bullet goes transonic and subsonic
    Events(Recipe),
    /// Fit the BC or the muzzle velocity to observations
    Fit(FitArgs),
    /// List the built-in presets and what they give
    Presets,
}

#[derive(Args, Clone)]
pub struct Inputs {
    /// Problem files and @presets, merged; a fact may be given only once
    #[arg(required = true, value_name = "FILE|@PRESET")]
    pub files: Vec<String>,
    /// Give or replace a fact, e.g. --set load.bc="0.30 lb/in2"
    #[arg(long = "set", value_name = "KEY=VALUE")]
    pub set: Vec<String>,
    /// Make a given fact unknown, e.g. --free load.bc (or --free wind)
    #[arg(long = "free", value_name = "KEY")]
    pub free: Vec<String>,
    /// Remove a fact or constraint the files give, e.g. --drop rifle.zero.height
    #[arg(long = "drop", value_name = "KEY")]
    pub drop: Vec<String>,
    /// Add an observation, e.g. --observe "elevation 3.9 mil at 600 yd"
    #[arg(long = "observe", value_name = "MEASURE VALUE at WHERE")]
    pub observe: Vec<String>,
    /// Units for results
    #[arg(long, value_enum, default_value_t = System::Imperial)]
    pub units: System,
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
    /// A question about the solved trajectory, e.g. --ask "distance yd at far zero"; repeat for more
    #[arg(long = "ask", value_name = "MEASURE [UNIT] at WHERE")]
    ask: Vec<String>,
}

#[derive(Args)]
struct TableArgs {
    #[command(flatten)]
    inputs: Inputs,
    /// Distances, e.g. "100 yd..1000 yd step 100 yd" [default: 100 to 1000, step 100, in yd or m]
    #[arg(long)]
    range: Option<String>,
    /// A column, with an optional unit, e.g. --show "elevation moa"; repeat for more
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
    /// A distance, e.g. --at "650 yd"; repeat for more
    #[arg(long = "at", required = true, value_name = "DISTANCE")]
    at: Vec<String>,
}

#[derive(Args)]
struct ZeroArgs {
    #[command(flatten)]
    recipe: Recipe,
    /// Also show the effect of moving the zero to this distance, e.g. --move "200 yd"
    #[arg(long = "move", value_name = "DISTANCE")]
    to: Option<String>,
}

#[derive(Args)]
struct MpbrArgs {
    #[command(flatten)]
    recipe: Recipe,
    /// Height of the vital zone, e.g. --vital "8 in"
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
    let system = args.inputs.units;
    let range = match &args.range {
        Some(r) => units::parse_range(r)?,
        None => {
            let unit = units::to_unit(1.0, system.distance()).recip();
            (100.0 * unit, 1000.0 * unit, 100.0 * unit)
        }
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
        let table = report::table(system, run.solution, &columns, range, args.csv)?;
        if args.csv {
            Ok(table)
        } else {
            Ok(report::table_summary(system, run.spec, run.built, run.solution) + &table)
        }
    })
}

fn run(cli: Cli) -> Result<String, String> {
    match cli.command {
        Command::Presets => Ok(presets()),
        Command::Check(inputs) => {
            let changes = commands::changes(&inputs, &commands::Plan::default());
            let spec = input::gather(&inputs.files, &changes)?;
            let built = build::build_for_check(&spec)?;
            let analysis = built.problem().analyse().map_err(report::error)?;
            Ok(report::check(&spec, &built, &analysis))
        }
        Command::Solve(args) => {
            let plan = commands::Plan {
                asks: args.ask.clone(),
                ..Default::default()
            };
            let system = args.inputs.units;
            commands::solved(&args.inputs, &plan, |run| {
                Ok(report::solve(system, run.spec, run.built, run.solution)
                    + &report::answers(system, &run.answers))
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

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
