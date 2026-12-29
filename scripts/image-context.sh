#!/usr/bin/env bash
# The pinned Source recipe archives src/, Cargo.toml, Cargo.lock and Dockerfile.
# Give Docker the same four notice paths in the local executable-only build.
lint_gate_notices=(LICENSE LICENSING.md NOTICE THIRD_PARTY_NOTICES.txt)

stage_lint_gate_image_context() {
    local context=$1 executable=$2 name
    mkdir -p "$context/src/distribution"
    install -m 755 "$executable" "$context/lint-gate"
    for name in LICENSE LICENSING.md NOTICE; do
        cmp -- "$name" "src/distribution/$name"
    done
    for name in "${lint_gate_notices[@]}"; do
        test -s "src/distribution/$name"
        install -m 644 "src/distribution/$name" "$context/src/distribution/$name"
    done
}

remove_lint_gate_image_context() {
    local context=$1 name
    rm -f -- "$context/lint-gate"
    for name in "${lint_gate_notices[@]}"; do
        rm -f -- "$context/src/distribution/$name"
    done
    if [[ -d "$context/src/distribution" ]]; then rmdir "$context/src/distribution"; fi
    if [[ -d "$context/src" ]]; then rmdir "$context/src"; fi
    rmdir "$context"
}
