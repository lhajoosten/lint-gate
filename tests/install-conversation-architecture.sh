#!/usr/bin/env bash
set -euo pipefail

provider="$PWD/scripts/install-conversation-architecture.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/scanner" "$work/publisher"
script="$work/publisher/install-conversation-architecture.sh"
cp "$provider" "$script"
cat > "$work/publisher/install-candidate-dependencies.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ -d "$1/.git" && "$2" == pnpm ]]
printf 'candidate-dependencies\n' >> "$INSTALL_LOG"
STUB
cat > "$work/bin/npm" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ "$*" == 'ci --prefix architecture-engine --ignore-scripts --no-audit --no-fund' ]]
printf 'installed\n' >> "$INSTALL_LOG"
STUB
chmod +x "$work/bin/npm"
export PATH="$work/bin:$PATH" INSTALL_LOG="$work/installed" GITHUB_ENV="$work/environment"
export GIT_AUTHOR_NAME=Fixture GIT_AUTHOR_EMAIL=fixture@example.invalid
export GIT_COMMITTER_NAME=Fixture GIT_COMMITTER_EMAIL=fixture@example.invalid
candidate="$work/candidate"
git init -q "$candidate"
mkdir -p "$candidate/.lint-gate"
commit_policy() {
    git -C "$candidate" add .
    git -C "$candidate" commit -qm "$1"
    git -C "$candidate" rev-parse HEAD
}
run() {
    : > "$INSTALL_LOG"
    : > "$GITHUB_ENV"
    (cd "$work/scanner" && bash "$script" "$candidate" "$1" "${3:-}")
    if [[ "$2" == install ]]; then
        expected=installed
        if [[ -n ${3:-} ]]; then
            expected=$'installed\ncandidate-dependencies'
        fi
        [[ $(cat "$INSTALL_LOG") == "$expected" ]]
        [[ $(cat "$GITHUB_ENV") == "LINT_GATE_DEPCRUISE=$work/scanner/architecture-engine/node_modules/.bin/depcruise" ]]
    else
        [[ ! -s "$INSTALL_LOG" && ! -s "$GITHUB_ENV" ]]
    fi
}

# A legacy policy enables the engine, but a nested policy takes precedence.
printf '{"architecture":{}}\n' > "$candidate/.lint-action.json"
legacy=$(commit_policy legacy)
run "$legacy" install
printf '{"mode":"strict"}\n' > "$candidate/.lint-gate/policy.json"
plain=$(commit_policy plain)
run "$plain" skip

# Candidate changes cannot select or suppress the trusted engine.
printf '{"architecture":{}}\n' > "$candidate/.lint-gate/policy.json"
architecture=$(commit_policy architecture)
run "$plain" skip
printf '{"mode":"strict"}\n' > "$candidate/.lint-gate/policy.json"
commit_policy candidate > /dev/null
run "$architecture" install

run "$plain" skip pnpm
run "$architecture" install pnpm
