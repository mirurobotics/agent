#!/bin/sh
COVGATE_ROOT="$REPO_ROOT/target/rusttools-covgate"
if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    cargo install --locked cargo-llvm-cov
fi
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 17d5f2e2bdd9a3f8e09b38150765d50001d4998e --root "$COVGATE_ROOT" lint-imports
