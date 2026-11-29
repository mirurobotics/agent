#!/bin/sh
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)

. "$REPO_ROOT/scripts/lib/install-lint-imports.sh"

export RUST_LOG="off"
cd "$REPO_ROOT/daemon"
# shellcheck disable=SC2086
exec lint-imports covgate --tightness-tolerance 1.0 -- $CARGO_TEST_ARGS
