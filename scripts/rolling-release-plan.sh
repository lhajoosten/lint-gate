#!/usr/bin/env bash
# Run in the disposable, protected Lint Gate Source checkout.
set -euo pipefail
revision=fc555a5265bc90d4d0d2b02a8e33540d71f15b2c
repo=lhajoosten/lint-gate
expected=${1:?expected checkout commit}
[[ $expected =~ ^[0-9a-f]{40}$ ]]
[[ ${TSS_REPO:?expected Source owner/name} == "$repo" ]]
[[ $(git rev-parse --is-shallow-repository) == false ]]
[[ $(git rev-parse HEAD) == "$expected" ]]
[[ $(git ls-remote --exit-code origin refs/heads/main | cut -f1) == "$expected" ]]
git fetch --no-tags --no-write-fetch-head origin 'refs/tags/*:refs/tags/*'
if ! git symbolic-ref -q HEAD >/dev/null; then
  if git show-ref --verify --quiet refs/heads/main; then
    test "$(git rev-parse refs/heads/main)" = "$expected"
    git switch main
  else
    git switch -c main
  fi
fi
[[ $(git symbolic-ref --short HEAD) == main ]]
case "$(git remote get-url origin)" in
  */lhajoosten/lint-gate|*/lhajoosten/lint-gate.git|*/@lhajoosten/lint-gate|*/@lhajoosten/lint-gate.git) ;;
  *) exit 2 ;;
esac
if [[ $(git remote get-url origin) != https://source.tanstack.com/@lhajoosten/lint-gate.git ]]; then
  git remote rename origin protected-source
  git remote add origin https://source.tanstack.com/@lhajoosten/lint-gate.git
fi
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
# The bootstrap subprocess has no Source credentials or operator npm config.
env -i PATH="$PATH" HOME="$scratch" GIT_TERMINAL_PROMPT=0 bash -eu -c '
  git init -q "$HOME/tool"
  git -C "$HOME/tool" fetch -q --depth=1 https://source.tanstack.com/@lhajoosten/rolling-release.git "$1"
  git -C "$HOME/tool" checkout -q --detach FETCH_HEAD
  test "$(git -C "$HOME/tool" rev-parse HEAD)" = "$1"
  npm install --prefix "$HOME/tools" --ignore-scripts --no-audit --no-fund pnpm@12.31.0
  cd "$HOME/tool"
  "$HOME/tools/node_modules/.bin/pnpm" install --prod --ignore-scripts --frozen-lockfile --reporter=silent
' bootstrap "$revision"
HOME="$scratch" GIT_NO_REPLACE_OBJECTS=1 GIT_TERMINAL_PROMPT=0 node "$scratch/tool/scripts/source-self.ts" "$expected" preview "$repo"
