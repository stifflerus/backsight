// SPDX-License-Identifier: GPL-3.0-or-later
//! The `backsight` command: small arms ballistics from what you know.
//!
//! Problem files describe a rifle, a load, the weather and what was observed.
//! Pass several and they are merged; anything not given is unknown, and the
//! solver works it out if the data allows.
mod build;
mod input;
mod report;
mod units;

use clap::{Args, Parser, Subcommand};
use report::{Column, System};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "backsight",
    version,
    about = "Small arms exterior ballistics from what you know",
    after_help = "Files are TOML. Names starting with @ are built-in presets; see `backsight presets`.\n\
                  Anything not given is unknown. `check` says what is free; `solve` and `table` need nothing free."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what is given, what is unknown, and how many unknowns the data leaves free
    Check(Inputs),
    /// Find the unknowns, with their uncertainties
    Solve(Inputs),
    /// Solve, then print a range table
    Table(TableArgs),
    /// List the built-in presets and what they give
    Presets,
}

#[derive(Args)]
struct Inputs {
    /// Problem files and @presets, merged; a fact may be given only once
    #[arg(required = true, value_name = "FILE|@PRESET")]
    files: Vec<String>,
    /// Give or replace a fact, e.g. --set load.bc="0.30 lb/in2"
    #[arg(long = "set", value_name = "KEY=VALUE")]
    set: Vec<String>,
    /// Make a given fact unknown, e.g. --free load.bc (or --free wind)
    #[arg(long = "free", value_name = "KEY")]
    free: Vec<String>,
    /// Units for results
    #[arg(long, value_enum, default_value_t = System::Imperial)]
    units: System,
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

/// Reads the inputs and builds the problem.
fn prepare(inputs: &Inputs) -> Result<(input::Spec, build::Built), String> {
    let spec = input::gather(&inputs.files, &inputs.set, &inputs.free)?;
    let built = build::build(&spec)?;
    Ok((spec, built))
}

fn run(cli: Cli) -> Result<String, String> {
    match cli.command {
        Command::Presets => {
            let mut out = String::new();
            for p in input::PRESETS {
                out.push_str(&format!("@{}  {}\n", p.name, p.about));
                for line in p.text.lines().filter(|l| !l.starts_with('[')) {
                    out.push_str(&format!("    {line}\n"));
                }
            }
            Ok(out)
        }
        Command::Check(inputs) => {
            let (spec, built) = prepare(&inputs)?;
            let analysis = built.problem().analyse().map_err(report::error)?;
            Ok(report::check(&spec, &built, &analysis))
        }
        Command::Solve(inputs) => {
            let (spec, built) = prepare(&inputs)?;
            let problem = built.problem();
            let solution = problem.solve().map_err(report::error)?;
            report::require_determined(&spec, &solution)?;
            Ok(report::solve(inputs.units, &spec, &built, &solution))
        }
        Command::Table(args) => {
            let system = args.inputs.units;
            let (spec, built) = prepare(&args.inputs)?;
            let columns = if args.show.is_empty() {
                report::default_columns(system, built.mass_kg.is_some())
            } else {
                args.show
                    .iter()
                    .map(|c| Column::parse(c, system))
                    .collect::<Result<Vec<_>, _>>()?
            };
            if built.mass_kg.is_none() && columns.iter().any(Column::needs_mass) {
                return Err("the energy column needs load.mass".into());
            }
            let range = match &args.range {
                Some(r) => units::parse_range(r)?,
                None => {
                    let unit = units::to_unit(1.0, system.distance()).recip();
                    (100.0 * unit, 1000.0 * unit, 100.0 * unit)
                }
            };
            let problem = built.problem();
            let solution = problem.solve().map_err(report::error)?;
            report::require_determined(&spec, &solution)?;
            let table = report::table(system, &solution, &columns, range, args.csv)?;
            if args.csv {
                Ok(table)
            } else {
                Ok(report::table_summary(system, &spec, &built, &solution) + &table)
            }
        }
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
