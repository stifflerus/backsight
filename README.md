# Backsight

> **Backsight**: *(surveying)* a reading taken back to a known point, used to work out unknown ones. *(shooting, chiefly British)* the rear sight of a rifle.

A free software engine for small arms exterior ballistics, written to be embedded in desktop, mobile and microcontroller programs. See [REQUIREMENTS.md](REQUIREMENTS.md) for the plan.

**Status:** the forward model works: given a load, weather and a zero, it computes the trajectory. The constraint solver is next. Results have been checked against exact solutions and finer calculation steps, but **not yet against another ballistics program or real shooting**.

- `crates/core`: the engine (`no_std`, no heap, no `unsafe`, `f32` or `f64`)
- `./check.sh`: formatting, lints, tests and a Cortex-M4F build (needs `rustup target add thumbv7em-none-eabihf`)
- `cargo run --release --example range_table`: prints a sample range table

Licensed under GPL-3.0-or-later; see [COPYING](COPYING).
