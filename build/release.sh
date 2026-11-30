#!/bin/sh
set -e

this_repo_root_dir=$(git rev-parse --show-toplevel)
cd "$this_repo_root_dir"

previous_tag=$(git tag -l 'v[0-9]*.[0-9]*.[0-9]*' \
    | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' \
    | grep -v -F -x "$(git tag --points-at HEAD)" \
    | sort -V \
    | tail -n 1)
echo "Previous tag: $previous_tag"

# Release build (no --snapshot)
# Builder image is pinned in build/Dockerfile
docker build \
    -f build/Dockerfile \
    --build-arg GORELEASER_PREVIOUS_TAG="$previous_tag" \
    --build-arg GORELEASER_ARGS="" \
    --secret id=GORELEASER_KEY,env=GORELEASER_KEY \
    --secret id=GITHUB_TOKEN,env=GITHUB_TOKEN \
    --target artifacts \
    --output type=local,dest=./build/dist \
    .
