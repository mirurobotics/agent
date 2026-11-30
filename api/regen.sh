#!/bin/bash
set -e

git_repo_root_dir=$(git rev-parse --show-toplevel)
this_dir=$git_repo_root_dir/api
codegen_dir=$this_dir/codegen

cd "$this_dir"

regen() {
    local spec=$1 codegen_name=$2 crate=$3
    local codegen_models_dir=$codegen_dir/$codegen_name/src/models
    local target_models_dir=$git_repo_root_dir/libs/$crate/src/models

    rm -rf "${codegen_dir:?}/$codegen_name"
    npx --yes @openapitools/openapi-generator-cli generate \
        -i "$spec" \
        -g rust \
        -t templates/rust \
        -o "codegen/$codegen_name" \
        --additional-properties=packageName="$crate"

    mkdir -p "$target_models_dir"
    rm -rf "${target_models_dir:?}"/*
    cp -r "$codegen_models_dir"/* "$target_models_dir"
}

regen specs/backend/v06.yaml backend backend-api
regen specs/device/v02.yaml device-v02 device-api-v02
regen specs/device/v03.yaml device-v03 device-api-v03
