#!/usr/bin/env bash
set -euo pipefail

revision=$(git rev-parse HEAD)
version=$(cargo +1.88.0 metadata --locked --no-deps --format-version 1 | jq -er '.packages[0].version')
cargo +1.88.0 build --locked --release
source scripts/image-context.sh
context=$(mktemp -d)
trap 'remove_lint_gate_image_context "$context"' EXIT
stage_lint_gate_image_context "$context" "${CARGO_TARGET_DIR:-target}/release/lint-gate"
image="ghcr.io/lhajoosten/lint-gate:sha-$revision"
docker build --platform linux/amd64 -f Dockerfile -t "$image" \
    --label org.opencontainers.image.source=https://github.com/lhajoosten/lint-gate \
    --label "org.opencontainers.image.revision=$revision" \
    --label "org.opencontainers.image.version=$version" "$context"
test "$(docker run --rm "$image" --version)" = "lint-gate $version"
