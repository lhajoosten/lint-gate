# Native qualification for #179

Reconstructed on Source main bb85d48 after #177 and #178. These are local results with Rust 1.101.0, Node 26.15.1 and Python 3.14.8 on Linux x86-64. The prior incremental archive was unavailable.

## Reproduce the verifier

Run qualification with Python assertions enabled. Optimized execution exits 2 before qualification. Use a private empty directory outside the checkout for LAB. Provision the [pinned engines](../../docs/native-engines.md) in a reviewed worker. Install the two npm graphs separately from their lockfiles with scripts disabled. The ESLint config imports plugins relative to its temporary directory. Never install packages inside a candidate checkout.

```sh
set -eu
mkdir "$LAB/dc" "$LAB/eslint" "$LAB/fixtures"
cp architecture-engine/package*.json "$LAB/dc/"
cp tests/native/eslint/package*.json "$LAB/eslint/"
for dir in "$LAB/dc" "$LAB/eslint"
do
  npm ci --offline --ignore-scripts --no-audit --no-fund --prefix "$dir"
done
export LINT_GATE_TEST_DEPCRUISE="$LAB/dc/node_modules/.bin/depcruise"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
cargo build --release --locked --offline
cli="$PWD/target/release/lint-gate"
python3.14 -IB tests/native/qualify.py --cli "$cli" --work "$LAB/fixtures"
python3.14 -IB tests/native/mutations.py --cli "$cli" --clean-fixture "$LAB/fixtures/clean"
mkdir "$LAB/eslint/tmp"
TMPDIR="$LAB/eslint/tmp" PATH="$LAB/eslint/node_modules/.bin:$PATH" \
  python3.14 -IB tests/native/eslint_cases.py --cli "$cli" --work "$LAB/eslint-cases"
```

The original 19 groups produced 59 checks. Four ESLint cases cover TSX, a warning after a supplementary Unicode character, a forbidden conditional hook despite an attempted config override, and a fatal parser diagnostic at line 1, byte column 20. The combined 63 signed receipts reproduced 18 passes, 19 blocks and 26 incomplete results. All 286 malformed controls returned 2. Oxlint reuses only the immediately previous immutable source within one job. Each diagnostic still validates its own path and span.

## Local OCI execution

Use the repository Dockerfile, a locally pinned Ubuntu base and BuildKit. Its package installation needs signed Ubuntu repositories or a populated cache. Do not mount credentials. Keep image publication disabled.

```sh
source scripts/image-context.sh
context=$(mktemp -d)
stage_lint_gate_image_context "$context" "$cli"
docker buildx build --pull=false --load --iidfile "$LAB/id" -f Dockerfile "$context"
remove_lint_gate_image_context "$context"
python3.14 -IB tests/native/replay.py --cli "$cli" --fixtures "$LAB/fixtures" \
  --eslint "$LAB/eslint-cases" --image "$(cat "$LAB/id")"
```

The first build left the notices directory at 0644. The corrected image passed version, binary and four notice comparisons as UID 65534. The four ESLint reports also matched on a networkless, read-only container using the fixture owner's unprivileged UID. Only the repo, evidence and detached signature are mounted. The test signing key stays outside.

## Controlled Product Tree experiment

Run `bash benchmarks/native/product-tree.sh "$PRODUCT_TREE" "$LAB/product"` on the exact Git object in the script. It needs a local copy of the specified runtime image, Python 3.14.8, pnpm 12.31.0, Node 26.15.1 and offline pnpm and uv stores populated from the snapshot lockfiles. The image is a local Linux execution environment, not production worker provenance. No application import, generator or custom plugin runs with credentials or networking. Keep output private.

The source snapshot lacks explicit ownership for vite-log.ts and generated clients and routes. The disposable copy assigns the file to the Node project, generates OpenAPI from the committed app without starting it, then runs the locked client and route generators. All 325 committed TS/TSX files had exactly one project owner. Oxlint ran 234 rules including the design plugin, with two warnings (no-shadow and consistent-return), no errors and no unresolved imports. The manifest binds revision, tree, runtime, configuration, lockfiles, schema, generated outputs and inventories by digest. It is an unsigned local observation.

Ruff and ty passed on 299 backend files. The original graph omitted 48 migration files. Adding an empty package marker only in the control expanded coverage to all 209 internal modules including the marker. Import Linter kept all 14 contracts, including the custom capability check. Neither control changes the consumer. Its original inputs still need reviewed ownership, generation and package mapping before enforcement.

## Production trust boundary

The synthetic fixtures use ephemeral keys. A protected operator must independently verify the worker image, runtime, actual exit and complete output for each planned job, and sign the exact receipt outside that worker. Verify the detached signature using `lint-gate check --root REPO --base BASE --candidate HEAD --evidence RECEIPT --signature SIGNATURE --explain` against the protected opt-in policy. Confirm that a changed byte, missing job, wrong revision or substituted worker returns 2, and a signed blocking defect returns 1. No production key or live broker was available. Keep independent required checks and release protections in place.
