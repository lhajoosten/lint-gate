#!/usr/bin/env bash
# Run in the trusted scanner or publisher checkout, never in the candidate.
set -euo pipefail

target=${1:?expected a Cargo target directory}
provider=lhajoosten/lint-gate
image=ghcr.io/$provider
revision=${PROVIDER_SHA:-}

build_source() {
    unset GH_TOKEN
    local start installed built
    start=$(date +%s%N)
    rustup toolchain install 1.88.0 --profile minimal
    installed=$(date +%s%N)
    cargo +1.88.0 build --locked --release --target-dir "$target"
    built=$(date +%s%N)
    if [[ -n "${LINT_GATE_ACTION_TIMING:-}" ]]; then
        printf '%s %s\n' "$((installed - start))" "$((built - installed))" > "$RUNNER_TEMP/lint-gate-startup-timing" || true
    fi
}

# The executable leaves the Ubuntu 24.04 image and runs against the host libc.
compatible_libc() {
    local libc
    libc=$(getconf GNU_LIBC_VERSION 2>/dev/null) || return 1
    [[ $libc =~ ^glibc[[:space:]]2\.([0-9]+)$ ]] && (( BASH_REMATCH[1] >= 39 ))
}

# Local Actions, mutable refs, timing rehearsals and non-Linux hosts retain
# the source build. Never resolve a moving ref a second time.
if [[ ${PROVIDER_REPOSITORY:-} != "$provider" || ! $revision =~ ^[0-9a-f]{40}$ ||
      ${RUNNER_OS:-} != Linux || ${RUNNER_ARCH:-} != X64 || -n ${LINT_GATE_ACTION_TIMING:-} ]] ||
   ! compatible_libc || ! command -v docker >/dev/null || ! command -v gh >/dev/null; then
    build_source
    exit 0
fi

if ! pull=$(docker pull "$image:sha-$revision"); then
    echo "No accessible image for $revision. Building the pinned source."
    build_source
    exit 0
fi

# Use the exact pulled manifest for both verification and extraction. No
# source fallback after a successful pull with missing or invalid provenance.
digest=$(sed -n 's/^Digest: //p' <<< "$pull")
[[ $digest =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "Invalid image digest" >&2; exit 1; }
ref="$image@$digest"
gh attestation verify "oci://$ref" --repo "$provider" --bundle-from-oci \
    --signer-workflow "$provider/.github/workflows/marketplace-release.yml" \
    --signer-digest "$revision" --source-digest "$revision" --deny-self-hosted-runners

container=$(docker create "$ref")
trap 'docker rm "$container" >/dev/null' EXIT
mkdir -p "$target/release"
docker cp "$container:/usr/local/bin/lint-gate" "$target/release/lint-gate"
echo "Installed $ref for $revision"
