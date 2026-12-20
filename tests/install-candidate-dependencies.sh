#!/usr/bin/env bash
set -euo pipefail

script="$PWD/scripts/install-candidate-dependencies.sh"
fixtures="$PWD/tests/fixtures/dependencies"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export RUNNER_TEMP="$work/runner"
mkdir "$RUNNER_TEMP"
export GIT_AUTHOR_NAME=Fixture GIT_AUTHOR_EMAIL=fixture@example.invalid
export GIT_COMMITTER_NAME=Fixture GIT_COMMITTER_EMAIL=fixture@example.invalid

prepare() {
    local candidate="$work/$1"
    git init -q "$candidate"
    cp "$fixtures/package.json" "$candidate/"
    case "${2:-$1}" in
        npm) cp "$fixtures/package-lock.json" "$candidate/" ;;
        pnpm)
            cp "$fixtures/pnpm-lock.yaml" "$candidate/"
            printf 'throw new Error("pnpmfile must not be executed");\n' > "$candidate/.pnpmfile.cjs"
            ;;
    esac
    git -C "$candidate" add .
    git -C "$candidate" commit -qm fixture
    printf 'untracked\n' > "$candidate/local-only"
}

expect_failure() {
    local expected=$1
    shift
    if "$@" > "$work/failure.log" 2>&1; then
        echo "Unexpected successful installation: $*"
        exit 1
    fi
    grep -Fq "$expected" "$work/failure.log"
}

for manager in npm pnpm; do
    prepare "$manager"
    candidate="$work/$manager"
    # The fixture has failing lifecycle scripts; successful installation proves they were skipped.
    bash "$script" "$candidate" "$manager"
    test -f "$candidate/node_modules/is-number/index.js"
    test -z "$(git -C "$candidate" status --porcelain --untracked-files=no)"
    test "$(cat "$candidate/local-only")" = untracked
    expect_failure 'fresh checkout without node_modules' bash "$script" "$candidate" "$manager"
done

# A missing or mismatched lockfile must fail without creating node_modules.
candidate="$work/mismatch"
git init -q "$candidate"
cp "$fixtures/package.json" "$candidate/"
expect_failure 'require a regular package-lock.json' bash "$script" "$candidate" npm
cp "$fixtures/package-lock.json" "$candidate/"
sed -i 's/"7.0.0"/"6.0.0"/' "$candidate/package.json"
git -C "$candidate" add .
git -C "$candidate" commit -qm mismatch
expect_failure 'does not satisfy' bash "$script" "$candidate" npm
test ! -e "$candidate/node_modules"

# Simulate an unsafe dependency tree escaping its installation directory. The
# installer must export committed files only and reject links to the host.
prepare escaped npm
mkdir "$work/bin"
cat > "$work/bin/docker" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
for argument; do
    case "$argument" in
        type=bind,source=*,target=/candidate,readonly)
            source=${argument#type=bind,source=}
            source=${source%,target=/candidate,readonly}
            ;;
        type=bind,source=*,target=/output)
            output=${argument#type=bind,source=}
            output=${output%,target=/output}
            ;;
    esac
done
[[ -f "$source/package.json" && ! -e "$source/.git" && ! -e "$source/local-only" ]]
mkdir "$output/node_modules"
ln -s /etc/passwd "$output/node_modules/escape"
STUB
chmod +x "$work/bin/docker"
export PATH="$work/bin:$PATH"
expect_failure 'link outside node_modules' bash "$script" "$work/escaped" npm
test ! -e "$work/escaped/node_modules"
