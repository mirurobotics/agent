#!/bin/sh
COVGATE_ROOT="$REPO_ROOT/target/rusttools-covgate"
cargo install --quiet --locked --git https://github.com/mirurobotics/rusttools --rev 6fd1732c3718e677969bf47250abe80636d27a0b --root "$COVGATE_ROOT" lint-imports
