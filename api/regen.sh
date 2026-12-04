#!/bin/bash
set -e

git_repo_root_dir=$(git rev-parse --show-toplevel)
this_dir=$git_repo_root_dir/api
codegen_dir=$this_dir/codegen

cd "$this_dir"

generate() {
    local spec=$1 crate=$2
    rm -rf "${codegen_dir:?}/$crate"
    npx --yes @openapitools/openapi-generator-cli generate \
        -i "$spec" \
        -g rust \
        -t templates/rust \
        -o "$codegen_dir/$crate" \
        --additional-properties=packageName="$crate"
}

copy_models() {
    local crate=$1
    local target_models_dir=$git_repo_root_dir/libs/$crate/src/models
    mkdir -p "$target_models_dir"
    rm -rf "${target_models_dir:?}"/*
    cp -r "$codegen_dir/$crate/src/models"/* "$target_models_dir"
}

specs=(
    "specs/backend/v06.yaml backend-api"
    "specs/device/v02.yaml device-api-v02"
    "specs/device/v03.yaml device-api-v03"
)

for spec in "${specs[@]}"; do
    generate "${spec% *}" "${spec#* }"
done
for spec in "${specs[@]}"; do
    copy_models "${spec#* }"
done
