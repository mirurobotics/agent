#!/bin/sh
# Runs rusttools' lint suite as configured in .lint-imports.toml: the custom
# linter, cargo fmt, machete, audit and clippy. Pass --no-fix to only check,
# as CI does. Run `cargo update` first to refresh Cargo.lock.
set -e
cd "$(git rev-parse --show-toplevel)"

cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 55e7a72ab701357c648924bb3f12d3d96da1c938 lint-imports
lint-imports lint "$@"
