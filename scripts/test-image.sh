#!/usr/bin/env bash
set -euo pipefail

image="ghcr.io/lhajoosten/lint-gate:sha-$(git rev-parse HEAD)"
source scripts/image-context.sh
for name in "${lint_gate_notices[@]}"; do
    docker run --rm --read-only --network none --entrypoint /usr/bin/cat "$image" \
        "/usr/share/doc/lint-gate/$name" | cmp -- "src/distribution/$name" -
done
starter="$PWD/examples/consumer/.lint-gate/policy.json"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
cd "$root"
git init -q
mkdir .lint-gate
echo '{"mode":"strict","limits":{"rust":1}}' > .lint-gate/policy.json
echo 'fn f() {}' > file.rs
echo '{"mode":"strict","minimum":100,"include":["*.rs"]}' > .lint-gate-coverage.json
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

candidate=$(git rev-parse HEAD)
printf 'SF:file.rs\nDA:1,0\nend_of_record\n' > lcov.info
status=0
output=$("${run[@]}" gate --base "$base" --candidate "$candidate" \
  --evidence-revision "$candidate" --lcov lcov.info) || status=$?
test "$status" = 1
jq -e '.gate.status == "blocking" and .gate.source == "blocking" and .gate.coverage.missed[0].line == 1' <<< "$output"
