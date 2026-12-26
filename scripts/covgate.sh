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
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 5c2d643cfa35ba30f35f573cd9799b4e91eb9dc5 --root "$COVGATE_ROOT" lint-imports

if [ -z "$CMD" ]; then
    exit 0
fi

export RUST_LOG="off"
cd "$REPO_ROOT/daemon"
# shellcheck disable=SC2086
exec "$COVGATE_ROOT/bin/lint-imports" $CMD -- $CARGO_TEST_ARGS
