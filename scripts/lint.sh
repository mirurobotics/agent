#!/bin/sh
# Runs rusttools' lint suite as configured in rusttools.toml: the custom
# linter, cargo fmt, machete, audit and clippy. Pass --no-fix to only check,
# as CI does. Run `cargo update` first to refresh Cargo.lock.
set -e
cd "$(git rev-parse --show-toplevel)"

cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 463d96514286172046ccf5b90834ae23753a2396 lint-imports
lint-imports lint "$@"
