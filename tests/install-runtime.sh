#!/usr/bin/env bash
# Exercise the installer without publishing an image or requesting credentials.
set -euo pipefail
export RUNNER_TEMP
RUNNER_TEMP=$(mktemp -d)
trap 'rm -rf "$RUNNER_TEMP"' EXIT
export PATH="$RUNNER_TEMP:$PATH" RUNNER_OS=Linux RUNNER_ARCH=X64
export PROVIDER_REPOSITORY=lhajoosten/lint-gate PROVIDER_SHA
PROVIDER_SHA=$(git rev-parse HEAD)
export IMAGE="ghcr.io/$PROVIDER_REPOSITORY" DIGEST
DIGEST=sha256:$(printf '%064d' 1)
export TRACE="$RUNNER_TEMP/trace"
target="$RUNNER_TEMP/build"
cat > "$RUNNER_TEMP/getconf" <<'STUB'
#!/usr/bin/env bash
case "$CASE" in
    musl) exit 1 ;;
    old) echo 'glibc 2.35' ;;
    *) echo 'glibc 2.39' ;;
esac
STUB
cat > "$RUNNER_TEMP/docker" <<'STUB'
#!/usr/bin/env bash
set -eu
echo "$*" >> "$TRACE"
case "$1" in
    pull)
        test "$2" = "$IMAGE:sha-$PROVIDER_SHA"
        test "$CASE" != missing
        echo "Digest: $DIGEST" ;;
    create)
        test -f "$RUNNER_TEMP/verified"
        test "$2" = "$IMAGE@$DIGEST"
        echo test-container ;;
    cp)
        test "$2" = test-container:/usr/local/bin/lint-gate
        cp "${CARGO_TARGET_DIR:-target}/release/lint-gate" "$3" ;;
    rm) test "$2" = test-container ;;
    *) exit 1 ;;
esac
STUB
cat > "$RUNNER_TEMP/gh" <<'STUB'
#!/usr/bin/env bash
set -eu
test "$*" = "attestation verify oci://$IMAGE@$DIGEST --repo $PROVIDER_REPOSITORY --bundle-from-oci --signer-workflow $PROVIDER_REPOSITORY/.github/workflows/marketplace-release.yml --signer-digest $PROVIDER_SHA --source-digest $PROVIDER_SHA --deny-self-hosted-runners"
test "$CASE" != invalid
touch "$RUNNER_TEMP/verified"
STUB
cat > "$RUNNER_TEMP/cargo" <<'STUB'
#!/usr/bin/env bash
set -eu
test -z "${GH_TOKEN:-}"
echo "$*" >> "$TRACE"
STUB
cp "$RUNNER_TEMP/cargo" "$RUNNER_TEMP/rustup"
chmod +x "$RUNNER_TEMP"/{gh,docker,cargo,rustup,getconf}

install_runtime() {
    : > "$TRACE"
    CASE="$1" GH_TOKEN=test bash scripts/install-runtime.sh "$target"
}
if install_runtime invalid; then exit 1; fi
test "$(wc -l < "$TRACE")" = 1
grep -q '^pull ' "$TRACE"
install_runtime missing
grep -qF "build --locked --release --target-dir $target" "$TRACE"
PROVIDER_SHA=main install_runtime mutable
test "$(head -1 "$TRACE")" = 'toolchain install 1.88.0 --profile minimal'
for host in old musl; do
    install_runtime "$host"
    test "$(head -1 "$TRACE")" = 'toolchain install 1.88.0 --profile minimal'
    grep -qF "build --locked --release --target-dir $target" "$TRACE"
done
install_runtime valid
cmp "${CARGO_TARGET_DIR:-target}/release/lint-gate" "$target/release/lint-gate"
grep -q '^rm test-container$' "$TRACE"
