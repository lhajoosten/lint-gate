#!/usr/bin/env bash
set -euo pipefail

image="ghcr.io/lhajoosten/lint-gate:sha-$(git rev-parse HEAD)"
starter="$PWD/examples/consumer/.lint-gate/policy.json"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
cd "$root"
git init -q
mkdir .lint-gate
echo '{"mode":"strict","limits":{"rust":1}}' > .lint-gate/policy.json
echo 'fn f() {}' > file.rs
git add .
git -c user.name=Fixture -c user.email=test@example.com commit --no-gpg-sign -qm base
base=$(git rev-parse HEAD)
run=(docker run --rm --network none --read-only --tmpfs /tmp --user "$(id -u):$(id -g)"
    -v "$root:/workspace:ro" -e GITHUB_EVENT_NAME=pull_request -e "LINT_GATE_PR_BASE=$base" "$image")
"${run[@]}" github-scan
echo 'fn f(b: bool) { if b {} }' > file.rs
cp "$starter" .lint-gate/policy.json
"${run[@]}" validate > /dev/null
git -c user.name=Fixture -c user.email=test@example.com commit --no-gpg-sign -qam candidate
status=0
output=$("${run[@]}" github-scan) || status=$?
test "$status" = 1
grep -qF 'file=file.rs' <<< "$output"
