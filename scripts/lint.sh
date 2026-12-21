#!/bin/sh
# Runs rusttools' lint suite as configured in .lint-imports.toml: the custom
# linter, cargo fmt, machete, audit and clippy. Pass --no-fix to only check,
# as CI does. Run `cargo update` first to refresh Cargo.lock.
set -e
cd "$(git rev-parse --show-toplevel)"

cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 3f062806725d812e383ebe0ec81d3af5b6b9bbda lint-imports
lint-imports lint "$@"
