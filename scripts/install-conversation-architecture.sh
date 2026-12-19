#!/usr/bin/env bash
# Run from the trusted scanner checkout. The verified base selects the engine.
set -euo pipefail

candidate=${1:?expected candidate repository}
base=${2:?expected verified base revision}
[[ "$base" =~ ^[0-9a-f]{40}$ ]]
git -C "$candidate" cat-file -e "$base^{commit}"

for policy in .lint-gate/policy.json .lint-action.json; do
    if git -C "$candidate" cat-file -e "$base:$policy" 2>/dev/null; then
        if git -C "$candidate" show "$base:$policy" | jq -e '.architecture != null' >/dev/null; then
            npm ci --prefix architecture-engine --ignore-scripts --no-audit --no-fund
            echo "LINT_GATE_DEPCRUISE=$PWD/architecture-engine/node_modules/.bin/depcruise" >> "${GITHUB_ENV:?}"
        fi
        break
    fi
done
