#!/usr/bin/env bash
# Use the provider's native checkout origin before any canonical-origin rename.
set -euo pipefail
export GIT_NO_REPLACE_OBJECTS=1 GIT_TERMINAL_PROMPT=0
expected=${1:?expected protected checkout commit}
[[ $expected =~ ^[0-9a-f]{40}$ ]]
[[ ${TSS_REPO:?expected Source owner/name} == lhajoosten/lint-gate ]]
[[ $(git rev-parse HEAD) == "$expected" ]]
[[ $(git rev-parse --is-shallow-repository) == false ]]
url=$(git remote get-url origin)
case "$url" in
  https://source.tanstack.com/*|http://*.tanstack-source.internal/*|https://*.tanstack-source.internal/*) ;;
  *) printf 'Unexpected native Git origin host\n' >&2; exit 1 ;;
esac
case "$url" in
  */lhajoosten/lint-gate|*/lhajoosten/lint-gate.git|*/@lhajoosten/lint-gate|*/@lhajoosten/lint-gate.git) ;;
  *) printf 'Unexpected native Git repository\n' >&2; exit 1 ;;
esac
if [[ $(git -c http.followRedirects=false ls-remote --exit-code origin refs/heads/main 2>/dev/null | cut -f1) != "$expected" ]]; then
  printf 'Native Lint Gate main changed or is unreadable\n' >&2
  exit 1
fi

base=80519ccd65c76f5d934f7beafaed29d84ae59ed6
head=cca53b2ee9d6c00f213e76fba0165d377bfe4a30
missing=0c7d1c9c0b7dcb2adcbd93dd26b7a99c9a4340b1
commits=(8e70e1a215ad393f3ea87ba576f8c201a9610b14
  6f424025ae91f9f670bf42e6a8fb529648101600 "$missing" "$head")

has_object() {
  git cat-file -e "$1^{commit}" 2>/dev/null
}

for sha in "$head" "$missing"; do
  if ! has_object "$sha"; then
    if ! git -c http.followRedirects=false fetch --no-tags --no-write-fetch-head --no-recurse-submodules origin "$sha" >/dev/null 2>&1 ||
        ! has_object "$sha"; then
      printf 'Native origin did not supply exact commit %s\n' "$sha" >&2
    fi
  fi
done

parent=$base
for sha in "${commits[@]}"; do
  if ! has_object "$sha"; then
    printf 'Missing exact PR #177 commit %s\n' "$sha" >&2
    exit 1
  fi
  [[ $(git cat-file commit "$sha" | git hash-object -t commit --stdin) == "$sha" ]]
  [[ $(git rev-list --parents --max-count=1 "$sha") == "$sha $parent" ]]
  parent=$sha
done
[[ $(git show -s --format=%T "$missing") == 84c38368502472b3f653a7d57dd648bdd3ac24c6 ]]
[[ $(git show -s --format=%T "$head") == c95bfa0271f4e054a9e6f9676bffbebc25ef2a31 ]]
[[ $(git -c http.followRedirects=false ls-remote --exit-code origin refs/heads/main 2>/dev/null | cut -f1) == "$expected" ]]

# A bundle needs a named ref. This ref is local to the disposable CI clone.
ref=refs/heads/verified-source-177
git update-ref "$ref" "$head" 0000000000000000000000000000000000000000
mkdir -m 700 release-recovery
git bundle create release-recovery/lint-gate-pr-177.bundle "$ref" "^$base"
git bundle verify release-recovery/lint-gate-pr-177.bundle
(cd release-recovery && sha256sum lint-gate-pr-177.bundle > SHA256SUMS)
