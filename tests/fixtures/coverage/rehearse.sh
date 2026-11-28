#!/usr/bin/env bash
set -euo pipefail
binary="$(realpath "${1:?pass path to lint-gate binary}")"
fixture="$(cd "$(dirname "$0")" && pwd)"
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT
cd "$repo"
git init -q
git config user.name fixture
git config user.email fixture@example.invalid
mkdir src
cp "$fixture/base.ts" src/work.ts
cp "$fixture/work.test.mjs" .
printf '%s\n' '{"mode":"strict","minimum":75,"include":["src/**/*.ts"]}' > .lint-gate-coverage.json
git add .
git commit -qm base
base="$(git rev-parse HEAD)"
cp "$fixture/candidate.ts" src/work.ts
git add src/work.ts
git commit -qm candidate
candidate="$(git rev-parse HEAD)"
node --test --experimental-test-coverage '--test-coverage-include=src/**' --test-reporter=lcov work.test.mjs > trace.lcov
"$binary" coverage --base "$base" --candidate "$candidate" --evidence-revision "$candidate" --lcov trace.lcov
