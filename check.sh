#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs every check, including the microcontroller build.
set -eu
cd "$(dirname "$0")"
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release -p backsight-core --target thumbv7em-none-eabihf
