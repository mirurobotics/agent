#!/bin/sh
COVGATE_ROOT="$REPO_ROOT/target/rusttools-covgate"
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 17d5f2e2bdd9a3f8e09b38150765d50001d4998e --root "$COVGATE_ROOT" lint-imports
