#!/bin/sh
# Runs: import linter, cargo fmt, machete, diet, audit, clippy.
# Run `cargo update` first to refresh Cargo.lock.
#
# Optional env:
#   LINT_FIX  — 1 = auto-fix (default), 0 = check-only (CI)
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)
cd "$REPO_ROOT"

LINT_FIX="${LINT_FIX:-1}"

echo "Custom Linter"
echo "-------------"
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev b0534239fff834429fda35f6db13a6ef64dacc2a lint-imports
FIX=""
if [ "$LINT_FIX" = "1" ]; then
    FIX="--fix"
fi
# shellcheck disable=SC2086
lint-imports --path "$REPO_ROOT/daemon/src" $FIX --config "$REPO_ROOT/.lint-imports.toml" --assert-paths "$REPO_ROOT/daemon/tests" "$REPO_ROOT/daemon/src"
# shellcheck disable=SC2086
lint-imports --path "$REPO_ROOT/daemon/tests" $FIX --config "$REPO_ROOT/.lint-imports.toml"
echo ""

echo "Cargo fmt"
echo "---------"
if [ "$LINT_FIX" = "1" ]; then
    cargo fmt --package miru-daemon
else
    cargo fmt --package miru-daemon -- --check
fi
echo ""

echo "Unused external dependencies"
echo "----------------------------"
cargo machete
echo ""

echo "Unused internal code"
echo "--------------------"
cargo diet
echo ""

echo "Security vulnerabilities"
echo "------------------------"
cargo audit
echo ""

echo "Clippy"
echo "------"
if [ "$LINT_FIX" = "1" ]; then
    cargo clippy --package miru-daemon --fix --allow-dirty --all-targets --all-features -- -D warnings
fi
cargo clippy --package miru-daemon --no-deps --all-targets --all-features -- -D warnings
echo ""

echo "Lint complete"
echo ""
