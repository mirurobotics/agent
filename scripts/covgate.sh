#!/bin/sh
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)

case "$1" in
"" | --install | --update) ;;
*)
    echo "usage: $0 [--install | --update]" >&2
    exit 2
    ;;
esac

COVGATE_ROOT="$REPO_ROOT/target/rusttools-covgate"
if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    cargo install --locked cargo-llvm-cov
fi
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 17d5f2e2bdd9a3f8e09b38150765d50001d4998e --root "$COVGATE_ROOT" lint-imports

if [ "$1" = "--install" ]; then
    exit 0
fi

export RUST_LOG="off"
cd "$REPO_ROOT/daemon"
if [ "$1" = "--update" ]; then
    # shellcheck disable=SC2086
    exec "$COVGATE_ROOT/bin/lint-imports" covratchet -- $CARGO_TEST_ARGS
fi
# shellcheck disable=SC2086
exec "$COVGATE_ROOT/bin/lint-imports" covgate --tightness-tolerance 1.0 -- $CARGO_TEST_ARGS
