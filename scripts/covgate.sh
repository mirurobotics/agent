#!/bin/sh
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)

case "$1" in
    "") CMD="covgate --tightness-tolerance 1.0" ;;
    --update) CMD="covratchet" ;;
    --install) CMD="" ;;
    *)
        echo "usage: $0 [--install | --update]" >&2
        exit 2
        ;;
esac

COVGATE_ROOT="$REPO_ROOT/target/rusttools-covgate"
if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    cargo install --locked cargo-llvm-cov
fi
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev c15f3a7b431b5eeb560dd8d883070dfdcda2b086 --root "$COVGATE_ROOT" lint-imports

if [ -z "$CMD" ]; then
    exit 0
fi

export RUST_LOG="off"
cd "$REPO_ROOT/daemon"
# shellcheck disable=SC2086
exec "$COVGATE_ROOT/bin/lint-imports" $CMD -- $CARGO_TEST_ARGS
