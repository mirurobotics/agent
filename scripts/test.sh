#!/bin/sh
set -e
REPO_ROOT=$(git rev-parse --show-toplevel)
cd "$REPO_ROOT"

RUST_LOG=off cargo test --package miru-daemon
