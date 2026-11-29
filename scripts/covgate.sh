#!/bin/sh
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)

cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 6fd1732c3718e677969bf47250abe80636d27a0b lint-imports

export RUST_LOG="off"
cd "$REPO_ROOT/daemon"
# shellcheck disable=SC2086
exec lint-imports covgate --tightness-tolerance 1.0 -- $CARGO_TEST_ARGS
