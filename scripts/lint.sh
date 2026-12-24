#!/bin/sh
# Runs rusttools' lint suite as configured in rusttools.toml: the custom
# linter, cargo fmt, machete, audit and clippy. Pass --no-fix to only check,
# as CI does. Run `cargo update` first to refresh Cargo.lock.
set -e
cd "$(git rev-parse --show-toplevel)"

cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 63434a3f18506cdb991a80b6b0a6abf5b8209837 lint-imports
lint-imports lint "$@"
