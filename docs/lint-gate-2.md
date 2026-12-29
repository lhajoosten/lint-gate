# Lint Gate 2.0 local candidate

This branch adds an opt-in, provider-neutral `lint-gate check`. A successful check covers every required native job, the existing source comparison and every declared test suite. Keep the existing required Source and GitHub checks during adoption. Nothing in this branch changes a remote workflow or publishes an image.

## Reproduce the local qualification

Build the trusted CLI outside a proposed change. Use the existing locked dependency cache. These commands do not install engines.

```sh
cargo build --locked --offline --release
python3.14 -I tests/native/collector.py
python3.14 -I tests/native/qualify.py --cli target/release/lint-gate --work "$PRIVATE_FIXTURES"
python3.14 -I tests/native/mutations.py --cli target/release/lint-gate \
  --clean-fixture "$PRIVATE_FIXTURES/clean"
```

Set `PRIVATE_FIXTURES` to an existing, empty, private directory. Use an unprivileged offline Linux worker with the [qualified engines](native-engines.md), Git, Python 3.14 and OpenSSL. The test creates temporary Git repositories and disposable test keys. It exercises permitted and forbidden edges in all three languages under both templates. It verifies allowed callers and protected entry points, including repeated Python imports. It checks resolved TypeScript settings, missing project inputs, type libraries and disabled type checking. It also checks workspace exclusions, Cargo policy changes, a registry dependency from the offline build cache, promoted warnings, unresolved and type-only imports, a missing Python dependency and an unbuilt Cargo target, preserving unrelated valid findings. The failure-injection test changes and re-signs the recorded outputs to exercise the verifier behind the signature check. These keys and the fixture runtime identifier are for local tests only.

## Inspect a local result

After qualification, inspect the effective edges, required engines and test suites without running another check. The following commands read the disposable fixture reports. They require jq. The output excludes signed inputs and raw tool output.

```sh
jq '{status, required: [.plan.jobs[] | {id, engine, version, files: (.files | length), type_coverage, rules, profile}]}' \
  "$PRIVATE_FIXTURES/clean/plan.json"

jq '{status, engines: [.engines[] | {id, status, issues, coverage_gap}], findings: [.findings[] | {path, start, rule, severity, dependency_path}]}' \
  "$PRIVATE_FIXTURES/clean/report.json"

jq '{status, engines: [.engines[] | {id, status}], tests: [.tests[] | {suite, status: .report.status}]}' \
  "$PRIVATE_FIXTURES/combined-evidence/report.json"
```

The Clean control’s `healthy-report.json` passes. Its `report.json` blocks the seeded defects and exposes native rule IDs and dependency witnesses. The combined fixture uses actual Ruff observations and small controlled LCOV, HTTP and adapter transcripts. Its `healthy-report.json` passes. Its `broken-report.json` keeps the protected 100 percent minimum, error response and adapter expectations despite edits in the candidate. Its final `report.json` is incomplete because the HTTP evidence names the wrong revision. Known blocking failures stay visible. The test only reads the transcripts. It does not execute application code or contact a service.

Use the protected `source-scan` or existing GitHub entry point to compare an unconfigured repository. A checkout without a trusted `.lint-gate/check.json` cannot pass `check`. The current development binary still reports `0.11.1` because version editing belongs to Rolling Release. Identify a development binary by its source commit and SHA-256. Mark the next compatible rollout of this branch as breaking for the scanner language change.

## Run a protected check

Supply exact lowercase commit IDs from trusted provider metadata. Use a protected Git object store with the base commit and a descendant merge candidate. The verifier reads committed blobs. Uncommitted edits, checkout filters and candidate policy changes do not define its rules. It enumerates both trees with [Git ls-tree](https://git-scm.com/docs/git-ls-tree) and streams ordinary [cat-file batch output](https://git-scm.com/docs/git-cat-file) by exact object ID. A matching path and blob in both trees can reuse the already verified bytes in an independent file. No writable inode is shared.

```sh
lint-gate check --root "$REPO" --base "$BASE" --candidate "$HEAD" --plan > "$PRIVATE/plan.json"
```

A valid preview exits 0 with `status: "preview"`. Never use that result for branch protection. The plan includes the source policy digest and scoring version, active baseline digest, changed protected paths, selected files, required versions, time limits, severity maps, native config bytes, template expansion, and test policy digests. Treat it as private. `plan_sha256` hashes compact serde JSON of the plan in its emitted field order, before pretty printing. Keep the original file and use the exact same trusted CLI for enforcement.

Have a **trusted broker** launch the fixed collection program on a separate credential-free, network-disabled, disposable worker per job. The worker must have the verified runtime image, immutable executables, offline dependencies and the matching Git objects. An example for one job follows.

```sh
python3.14 -I /opt/lint-gate/scripts/collect-native.py \
  --plan "$PRIVATE/plan.json" --repo "$REPO" \
  --runner-sha256 "$VERIFIED_RUNTIME_SHA256" --only "$JOB_ID" > "$OUTPUT/run.json"
```

The broker assembles the records and signs the exact UTF-8 envelope bytes. See [Evidence and trust](#evidence-and-trust). Supply the signature as 64 raw bytes. Only this command gives the combined verdict.

```sh
lint-gate check --root "$REPO" --base "$BASE" --candidate "$HEAD" \
  --evidence "$PRIVATE/receipt.json" --signature "$PRIVATE/receipt.sig" --explain
```

Omit `--explain` for compact reports without the private plan. The default report still has engine status, scope and configuration digests. The process exits 0 for a complete pass, 1 for a complete blocking result and 2 for incomplete required analysis. Incompleteness outranks known violations. Do not pipe this through a command that hides the exit status.

## Trusted policy

Keep the existing `.lint-gate/policy.json` or legacy `.lint-action.json` and its matching baseline. The new check requires strict or baseline source mode. Standalone commands keep their previous modes. Add `.lint-gate/check.json` to the protected base. The following example intentionally has nonfunctional placeholders. The public key is 32 raw Ed25519 public key bytes in hex. The runner identifier is the SHA-256 digest of the independently verified immutable runtime, also in hex. Never commit a private key.

```json
{
  "schema": 1,
  "public_key": "REPLACE_WITH_BROKER_PUBLIC_KEY_HEX",
  "runner_sha256": "REPLACE_WITH_APPROVED_RUNTIME_SHA256",
  "engines": [
    {
      "id": "python-lint",
      "engine": "ruff",
      "root": "backend",
      "paths": ["src", "tests"],
      "config": "backend/ruff.toml",
      "rules": [
        {"id": "F401", "severity": "error"},
        {"id": "F821", "severity": "error"}
      ]
    },
    {
      "id": "python-types",
      "engine": "ty",
      "root": "backend",
      "paths": ["src", "tests"],
      "config": "backend/ty.toml",
      "rules": [{"id": "invalid-assignment", "severity": "error"}]
    }
  ],
  "architecture": [
    {
      "id": "orders",
      "engine": "import-linter",
      "root": "backend/src",
      "package": "orders",
      "template": "clean@1",
      "roles": [
        {"name": "model", "role": "domain"},
        {"name": "service", "role": "application"},
        {"name": "delivery", "role": "adapter"}
      ],
      "forbid": [{"from": "delivery", "to": "model"}]
    }
  ],
  "tests": ["coverage", "http", "adapter"]
}
```

Only declare suites that you actually require. Every listed suite requires both its existing base policy and signed evidence. Omitting a suite from a new check does not replace an independent existing required check. The example maps a small set of rule IDs. Inventory the actual enabled native rules before rollout. An unexpected diagnostic ID makes the run incomplete until reviewed. The native configuration enables rules. A [named Import Linter job](native-engines.md#native-python-contracts) can derive the complete error map from trusted TOML. Ruff, ty and Import Linter can all use one protected Python project file. A mapping can promote a warning and cannot lower a native error. Explicit error findings block.

- Use 1 to 32 jobs, or test suites alone. Job IDs must start with an ASCII letter and contain at most 48 ASCII letters, digits, underscores or hyphens. Config file paths are repository-relative. Selections are one to 64 exact files or directory prefixes relative to the job root. Use `.` for the whole root. Overlapping inputs for the same engine, empty selections and unassigned profile files fail closed.
- The check uses committed regular files only. It rejects symlinks, submodules, unsafe paths and tracked `node_modules` or `.venv` entries. Supply approved dependencies in the worker, separately from candidate files. A profile owns the complete declared root or Python package. Native job paths do not inherit scanner exclusions.
- Engine versions are part of the reviewed schema implementation. The runtime digest pins the entire toolchain and the collector. Change both under review when necessary. Generate fresh evidence after any revision change, including moves, deletes, lockfiles, dependencies and generated sources.
- The trusted base selects explicit configuration bytes and the signature key. Candidate edits to those files appear in `changed_policies` in the plan. They cannot change the active job. Implicit type-aware TS settings and Cargo toolchain, lint, feature and target settings are protected against candidate changes. Use a separate reviewed migration for them. Continue using the established policy preview and baseline-review commands for individual scanner deltas.

## Architecture profiles

The [native-engine contract](native-engines.md) lists the exact supported graph scopes. A profile instance maps names to roles. No project directory names are built into the templates. Unlisted edges between distinct names are forbidden. A self-reference within one mapping is left to the native cycle check.

| Template | Required roles | Permitted directed edges |
| --- | --- | --- |
| `clean@1` | `domain`, `application`, `adapter` | application → domain, adapter → application, adapter → domain |
| `modular@1` | One or more `slice` mappings, optional `shared` | slice → shared |

Map two to sixteen distinct siblings. An additional `forbid` can remove a specific permitted edge once. Invalid directions, duplicate names, unknown roles, stale versions and attempts to add permissions fail validation. Each effective plan lists allowed and denied named edges, stable rule IDs and cycle semantics. For example, `lg_5_model_delivery` forbids the edge from `model` to `delivery`. The length prefix avoids collisions. `lg_cycles` reports a native cycle or cycle-breaking edge.

For a monorepo, declare separate jobs with unique IDs. For TypeScript, map the immediate directories of the selected root. For Python, declare a single importable package and map its immediate subpackages. For Rust, map the exact package names from the resolved workspace. Put these objects in the same `architecture` array as needed.

```json
[
  {
    "id": "web-features",
    "engine": "dependency-cruiser",
    "template": "modular@1",
    "root": "frontend/src",
    "roles": [
      {"name": "checkout", "role": "slice"},
      {"name": "catalog", "role": "slice"},
      {"name": "ui", "role": "shared"}
    ]
  },
  {
    "id": "crate-boundaries",
    "engine": "cargo-metadata",
    "template": "clean@1",
    "root": "rust",
    "roles": [
      {"name": "ledger", "role": "domain"},
      {"name": "use-cases", "role": "application"},
      {"name": "postgres", "role": "adapter"}
    ]
  }
]
```

Composition is by independent, non-overlapping scopes for the same engine. No cross-language import resolution is inferred. Use HTTP examples and adapter scenarios for contracts crossing that boundary. Existing callable, nesting, complexity and source-duplication rules still apply under the source policy. The gate does not judge architecture from folder names or reimplement language style rules.

## Evidence and trust

The broker is an external trust boundary. This repository supplies a verifier and an **unsigned** producer. It does not provision workers, store a signing key, sign arbitrary client submissions or claim that a revision field proves execution.

1. Independently validate the trusted CLI, base, candidate, generated plan, image digest, immutable dependency inputs and runtime. Supply the verified plan outside the candidate tree. Verify worker isolation and its output channel.
2. Run each engine in an unprivileged sandbox without secrets, outbound network, provider write tokens, writable shared caches, access to sibling jobs or access to the broker. Keep Git configuration, PATH and Cargo home trusted. Enforce wall, memory, process and output limits outside the worker too. Compilers, build scripts, procedural macros and plugin systems can execute code. A Python environment cleanup or a non-root UID alone does not provide isolation.
3. Collect the complete exit status and exact stdout from each authenticated worker. Require successful completion of the collector and the fixed command identity, scope, config and timeout. Treat worker failures, unexpected stderr, partial logs, or missing status as incomplete. Never sign a candidate-supplied receipt. For reviewed local fixtures only, omitting `--only` runs up to two jobs in the same worker and assembles an unsigned envelope. `--tests` then accepts `coverage.info`, `http.json` and `adapter.json` from a protected evidence directory.
4. Bind test reports to the independently observed revision and trusted test execution. Include the exact reviewed policy digest for each suite. Keep test execution separate. The verifier only reuses existing data validators. It never evaluates command strings from a repository or a test record. When the base scanner itself uses the existing dependency-cruiser integration, keep that trusted executable on the verifier and run the entire comparison away from credentials as well.
5. Sign the finished envelope once outside every worker. Protect reports and plans like source code. Rotate compromised signer keys in protected policy and invalidate affected receipts.

The envelope has exactly the following keys. Use lowercase hex strings for hashes. Test evidence and stdout are raw text encoded as JSON strings.

| Object | Keys |
| --- | --- |
| Envelope | `schema`, `base`, `candidate`, `runner_sha256`, `plan_sha256`, `runs`, `tests` |
| Each required run | `id`, `engine`, `version`, `config_sha256`, `scope_sha256`, `elapsed_ms`, `exit_code`, `workspace`, `stdout` |
| Type-aware Oxlint runs only | Add `typescript` with `version` (the exact planned `tsrs_version`) and `projects`. Each entry carries `config` plus `base` and `candidate` containing the complete native `--showConfig` JSON as text. |
| Clippy runs only | Add `cargo_inventory` containing raw Cargo metadata JSON from the independent target inventory |
| Each required suite | `suite`, `policy_sha256`, `evidence` |

`workspace` is the absolute job root inside the worker. Native paths must resolve into the exact selected files. The scope digest binds the root and sorted source filenames. For Clippy the plan also lists `cargo_manifests` and the plan digest binds that inventory. The signed candidate commit binds the full dependency closure in Git. Runtime dependencies are bound by the approved runner digest. The verification budget is 32 MiB for the envelope and 8 MiB per engine output, with separate 8 MiB caps for the Cargo inventory and all TypeScript configuration outputs in a job. Protected check and engine configuration files are limited to 512 KiB each. Each job must finish strictly before its declared deadline. No best-effort partial pass is available.

## Compatibility and adoption

| Existing surface | Migration |
| --- | --- |
| `scan`, `compare`, `gate`, baselines, policy preview | Keep existing commands, supported-language scores and report versions. The scanner remains independently runnable. |
| C++ and headers | Breaking removal. Stay on v0.11.1 until another reviewed engine covers that scope. Explicit retired settings fail with exit 2. Keep the C compiler required to build Tree-sitter. |
| Existing dependency-cruiser config | Keep the 17.3.8 integration and native rule arrays. Qualify the 18.9.1 constrained template path separately before migrating. |
| `coverage`, `http-contract`, `adapter-contract` | Standalone formats remain available. The signed wrapper binds their existing inputs to the required plan. |
| TanStack Source and GitHub | Existing entry points, comment permissions and required checks remain unchanged. Enforce the new command only from a protected runner after validating both positive and negative controls. |
| `check` | New opt-in policy schema 1 and JSON report format 1. No provider writes. The release version is left to the existing release process. |

The combined report keeps the legacy source report under `source`. Native `findings` retain the job, engine and version, native rule ID, original and effective severity, path, message and available location. Columns are one-based UTF-8 bytes. Where the engine only reports a line, file or package, no column is invented. Dependency witnesses use `dependency_path`. Exact duplicates within a job collapse. Distinct tool IDs, rules, spans and paths stay distinct. Required jobs are listed even when a signature or entire receipt is missing. Located parsing and resolution failures are listed under `engines[].issues`. Test reports appear under `tests`.

See the [benchmark report](../benchmarks/native/README.md) for measured trade-offs and the [roadmap](lint-gate-2-roadmap.md) for remaining qualification work.
