# Backsight

> **Backsight**: *(surveying)* a reading taken back to a known point, used to work out unknown ones. *(shooting, chiefly British)* the rear sight of a rifle.

A free software engine for small arms exterior ballistics, written to be embedded in desktop, mobile and microcontroller programs. See [REQUIREMENTS.md](REQUIREMENTS.md) for the plan.

**Status:** the forward model, the single-shot constraint solver and a command line work. Describe a shot by what you know (a zero, observed drops, chronograph readings, priors such as "BC 0.30 ± 5 %"), and the solver finds the unknowns, their uncertainties and correlations, and marks as free any the facts leave undetermined. Results have been checked against exact solutions, finer calculation steps, finite differences and Monte Carlo, but **not yet against another ballistics program or real shooting**.

- `crates/core`: the engine (`no_std`, no heap, no `unsafe`, `f32` or `f64`)
- `crates/cli`: the `backsight` command: problem files in, reports, tables and CSV out ([guide](crates/cli/README.md))
- `./check.sh`: formatting, lints, tests and a Cortex-M4F build (needs `rustup target add thumbv7em-none-eabihf`)
- `cargo run --release --example range_table`: prints a sample range table
- `cargo run --release --example uncertainty`: reproduces the BC and v0 uncertainty table in the requirements
- `cargo run --release --example timing`: times a trajectory and some solves

Licensed under GPL-3.0-or-later; see [COPYING](COPYING).
