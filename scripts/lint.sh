#!/bin/sh
# Runs rusttools' lint suite as configured in rusttools.toml: the custom
# linter, cargo fmt, machete, audit and clippy. Pass --no-fix to only check,
# as CI does. Run `cargo update` first to refresh Cargo.lock.
set -e
cd "$(git rev-parse --show-toplevel)"

cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev bf20ca8f34de3ce5db866fe35ded938cb2741f1b lint-imports
lint-imports lint "$@"
