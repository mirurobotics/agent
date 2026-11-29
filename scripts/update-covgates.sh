#!/bin/sh
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)

. "$REPO_ROOT/scripts/lib/install-covgate.sh"

export RUST_LOG="off"
cd "$REPO_ROOT/daemon"
# shellcheck disable=SC2086
exec "$COVGATE_ROOT/bin/lint-imports" covratchet -- $CARGO_TEST_ARGS
