#!/usr/bin/env bash
set -euo pipefail

revision=$(git rev-parse HEAD)
version=$(cargo +1.88.0 metadata --locked --no-deps --format-version 1 | jq -er '.packages[0].version')
cargo +1.88.0 build --locked --release
context=$(mktemp -d)
trap 'rm -f "$context/lint-gate"; rmdir "$context"' EXIT
cp "${CARGO_TARGET_DIR:-target}/release/lint-gate" "$context/lint-gate"
image="ghcr.io/lhajoosten/lint-gate:sha-$revision"
docker build --platform linux/amd64 -f Dockerfile -t "$image" \
    --label org.opencontainers.image.source=https://github.com/lhajoosten/lint-gate \
    --label "org.opencontainers.image.revision=$revision" \
    --label "org.opencontainers.image.version=$version" "$context"
test "$(docker run --rm "$image" --version)" = "lint-gate $version"
