# Local Lint Gate 2.0 measurements

See [the complete tables](measurements.md), [raw samples](results), [test coverage](coverage.md) and [engine contracts](../../docs/native-engines.md). All runs were local. No service, hosted workflow or registry was used.

## Findings

The one-file PR produced the **same blocking JSON and exit 1** on both releases for every snapshot and every iteration. The table shows warm medians for the original and candidate binaries. Wall and CPU time are in milliseconds. Peak RSS is in MiB. The repeat uses a separate run of the same experiment. See [measurements.md](measurements.md) for the first observation, spread, pre-exported scans, stage profiles and process-level data.

| Project | PR wall | Repeat PR wall | PR CPU | PR peak RSS |
| --- | ---: | ---: | ---: | ---: |
| Lint Gate | 1,061 → 516 | 1,113 → 433 | 953 → 733 | 11.5 → 15.7 |
| Rivet | 3,997 → 661 | 1,542 → 525 | 3,430 → 1,432 | 14.0 → 18.4 |
| Python sample | 638 → 262 | 724 → 242 | 602 → 344 | 7.0 → 9.2 |
| Product Tree | 20,668 → 4,580 | 14,480 → 2,031 | 17,738 → 10,339 | 33.8 → 40.4 |

The primary warm median fell on all four inputs. Lint Gate, Rivet and the Python sample subset were below one second. Product Tree needed 4.58 s. The primary PR runs used less median CPU but about 2.2–6.6 MiB more peak memory. Standalone scanning also got faster, while its median CPU went up on three of the four trees. On the earlier build the same changed Product Tree file took 2.21 s in the primary run. The scanner code did not change between those measurements. In the independent repeat Product Tree needed 2.03 s on the corrected build. The one-minute load ranged from 7.3 to 12.9 at the primary run’s endpoints, compared with 2.8 and 2.3 in the earlier primary run. The same changed-function verdict held across all four runs. These are observations on a shared host. They do not predict a fixed speedup.

The real native experiments used unchanged project inputs with a test-only policy overlay. The original source comparison passed on all four. Columns show warm median milliseconds. The last timing column is the median paired cost of planning, signing and verification including source comparison. It is calculated within each iteration before taking the median. Independent column medians need not sum to the combined median.

| Project | Original source | Native | Combined | Outside native | Combined status |
| --- | ---: | ---: | ---: | ---: | --- |
| Lint Gate | 4,241 | 56,202 | 59,044 | 1,964 | blocking |
| Rivet | 1,561 | 1,015 | 1,551 | 471 | passed |
| Python sample | 397 | 3,744 | 4,124 | 380 | incomplete |
| Product Tree | 19,437 | 21,665 | 28,878 | 6,345 | passed |

Rivet and the Python sample subset stayed below a second **outside** their native intervals. Lint Gate and Product Tree did not. No full combined median was below a second. Cold Clippy alone took 411.4 s for the original Lint Gate tree and 452.7 s for Rivet. Their respective warm Clippy medians were 55.5 s and 0.68 s. Lint Gate hit genuine denied lints and repeated compilation. Rivet could reuse its unchanged successful build. The first combined peaks on those two projects were dominated by the compiler. See [the phase measurements](measurements.md#phase-measurements) for CPU and RSS.

Two verdicts require particular care. Python sample had two unresolved imports. Product Tree passed the restricted command set shown here, but the separate type-aware frontend and Python architecture probes were incomplete. Retain the current independent checks. No test in this table qualified a replacement for the full Product Tree pipeline.

**Where time went.** In a separate [Source profile](measurements.md#source-stage-profile) for Product Tree, copying committed inputs took 999 ms. Parsing and scoring accumulated 8.30 s and 8.40 s across overlapping worker spans. The total measured 7.73 s. On the tiny Clean graph, the [warm process medians](measurements.md#engine-startup-and-architecture-jobs) were 646 ms for Cargo metadata, 4.35 s for Dependency Cruiser and 1.58 s for Import Linter. Import Linter’s independent version command even took 1.67 s. The variance makes graph time by subtraction unreliable.

The seeded controls produced **29 expected detection labels**. Native tools reported 24. The original scanner independently reported two parameter-count violations. Three additional labels came from applying the crate policy to Cargo’s graph. The combined result covered all 29. There were no additional labels on the four violating controls or the four healthy controls. This is a deliberately small corpus of known examples. Do not extrapolate its false-positive rate or assume that a single native tool can replace any existing check.

## Exact inputs

The recorded implementation hashes identify local benchmark builds. Public commit `45f8038b66ec45c89026d1827d1aaef3d4dbc372` contains the same Rust implementation, worker and dependency lock as the measured candidate. The MIT distribution commit `2db096bf2a45e72869b07c14f47ac4f429be4f40` adds notice packaging and its tests. The comparison base for this PR incorporates the intervening banner-only change in #175. The archived timings remain tied to the original input trees.

The baseline is Source main `d13555373562bb9f8718069c3e6bc600db6aabda`. The measured candidate is `d1adb706e9333de93438766ad834d29874e893e8`. Both release builds use the locked dependencies of their own revision. The source, native and defect tables validate the SHA-256 of both binaries. The original CLI digest was `36c716a2a31c64546b7cf60816e3c7ddf8048b982dede6e8dc7810c353d3edcc`. The candidate digest was `b246fcaa15ff3d352c43a5021077bddd01243cdcd992c914e551f091e27a4772`. The fixed collector script had SHA-256 `9b14bd6f9fc904700cc9b193cfabebae4c3b792f728be5041898d2f68c3d1f6e`. The collector hash alone cannot attest a production runner. The image build and coverage binary are separate.

| Source repository | Reviewed commit | Git tree used | Scope |
| --- | --- | --- | --- |
| Lint Gate | `d13555373562bb9f8718069c3e6bc600db6aabda` | `e0e17e180a8ed860f2d0a15293c363d5c8d40740` | All 200 files. The legacy policy selects 34. |
| Rivet | `00af4c4d9d2cd1a0c64ef327bd98314a2af88ac7` | `3c5858901fcbea73012bdc3b2e9fce16537aa7c1` | All 94 files. The legacy policy selects 66. |
| Python sample | Private revision | `f831e00cc0b1245c3f6f1bfec6c02cc93e3e5c3b` | Reconstructed production subset of 28 Python files plus six project files. |
| Product Tree | `b7eed9d630d8897b75c4a1ea0b03da02a1db4c96` | `8575e620dbd058150c2ea9da1d57d610cf1acabb` | All 720 files. The legacy policy selects 579. |

The trees are independent read-only snapshots from TanStack Source. The Lint Gate copy was reinitialized with the same tree. The Python sample was hydrated by authorized file reads at one pinned commit. Three test files did not match their reported sizes, so no tests from that repository are represented. The local subset tree digest identifies the measured content. The project name, upstream commit and source filenames are withheld. Paths for that input in the tables are aliases. The private archive retains the exact input map.

[workloads.py](workloads.py) verifies the original tree and then verifies the exact exported tree again before adding benchmark overlays. [pr.py](pr.py) changes one existing file in a temporary Git repository. The native project harness adds a protected test key, engine policy and any needed derived configs. It asserts the overlay path list and uses a distinct candidate commit with identical inputs. The gate and standalone processes see the **same engine outputs** during each native sample. Source permissions, local test timestamps, keys and runtime locations can change synthetic commit, config and report hashes between runs. Reference hashes identify the actual observed run. No private keys, signed receipts or consumer source are included.

## What was measured

- **CLI only.** [scanner.py](scanner.py) alternates which release runs first. It invokes `--version`, `scan --root .` and `compare --root . --base-root . --explain`. An extra timed profile follows the measured scans. Both verdict and complete stdout must be byte-identical across repeats and versions. The same-tree comparison tests reuse. Only the next scenario measures a changed PR.
- **Small PR.** [pr.py](pr.py) adds one function with 12 decision points in Rust, Python or TSX, then runs `source-scan --root . --base BASE --head HEAD`, including independent merge reproduction and policy selection. A passing harness requires the same exit 1, same byte-for-byte JSON and exactly one new blocking cyclomatic-complexity finding at the edited path. The earlier-stage profile and wall times come from separate runs. Concurrent parse and scoring times can overlap.
- **Projects.** [native.py](native.py) times existing comparison, the new plan, native commands, test signing and signed verification. Native is a serial, pre-exported run of the same [fixed invocations](../../scripts/collect-native.py), including initialization and the independent Cargo inventory. Combined includes preview, that exact native work, local receipt construction and signing, verification and source comparison. The first export and fixture setup are outside this interval. The legacy control uses a pre-exported tree too. Verification materializes both revisions. `checked.source` must equal the legacy report, and normalized reports must be stable. Tool exits are retained separately from the gate's exit.
- **Defects.** [seeds.py](seeds.py) runs the full producer with separate source exports, fresh target directories, version checks and up to two concurrent jobs. Native includes the unsigned worker and its exports. Its own process exit reports collection success. The verifier applies the actual lint exits. Combined includes preview, collection, test signing and verification. Every repeat validates expected findings, native rule IDs and paths independently extracted from the raw results, source-report equality, equivalent repeated verdicts and byte-identical normalized output. A final verifier-only run records stage timings. See [the fixture code](../../tests/native/qualify.py) for the controls.
- **Startup.** [startup.py](startup.py) measures a fresh process for each tool’s version command, then separate native graph invocations on the same Clean fixture. Startup is a proxy for executable and runtime initialization. Subtracting two independent runs would not isolate graph cost.
- **Earlier protected-input experiment.** [replay.py](replay.py) compares `62e58c7217126c76d63529e02d3da50cd256fb68` and `bb7b7575d828219ff16206ddf25786a3fc55ddab` on the same signed fixtures from the first revision. The latter also contains the typed native TOML parser. No native tool reruns are timed here. Outputs and statuses matched between builds. Later Git compatibility work replaces the intermediate batch format. Do not rely on that intermediate version for deployment.

### Native coverage limits

The observed engine file counts are in [the native tables](measurements.md#individual-native-processes). The credential-free local overlay is an experiment. It does not qualify a consumer's complete production workflow.

- Lint Gate and Rivet use pinned Clippy, locked default features, all workspace targets and `-D warnings` on Linux. An empty target directory is used for the first iteration. Later iterations may reuse build products only on the identical tree in the same disposable project. The Cargo registry is cached. Clippy can recompile failed targets. `CARGO_PROFILE_DEV_DEBUG=0` applies to both sides of this comparison.
- The Python sample uses its Ruff project settings, Import Linter contracts and ty settings on production source. Two imports lack installed dependencies. Retain the incomplete verdict until the dependency closure is available.
- Product Tree uses the backend's Ruff and ty settings for `app` and `tests`. The frontend sample runs Oxlint on `src` and `vite.config.ts` using only the reviewed built-in plugins, categories and literal non-type-aware rule subset extracted from its config. Dynamic restricted-import lists, custom JS plugins and type-aware coverage are outside this sample. Its clean result does not authorize removal of any existing checks.
- A [separate type-aware probe](typed.py) uses the same built-in subset and real TypeScript project references. All 288 selected roots were accounted for, 287 in the app and one in the Node project. Oxlint diagnosed missing `vite/client` and `node` type libraries. The [recorded verdict](results/typed.json) is incomplete. Keep the frontend compiler and plugin checks.
- Product Tree's Python architecture requires a separate check. The [graph inventory](python_graph.py) extracted all 13 built-in declarations from the exact policy and deliberately did not load the project's executable capability plugin. All six protected and seven forbidden contracts were kept. The native summary counted 216 files including external modules. A [separate inventory](results/python_graph.json) with Grimp 3.21 found **160 internal modules for 208 Python files**. All 48 omitted files were in the migrations version directory. Lint Gate rejected the unapproved custom class and also rejected the built-in-only preview on this package tree. This sample cannot establish complete architecture enforcement. No migration source was removed and neither the policy nor the snapshot was changed.
- Both Python projects use the reviewed ty table with a worker-only extra search path into an immutable offline dependency copy. [The inputs record](results/inputs.json) identifies that copy. No environment from a consumer workspace was activated.
- The seven-engine Clean and modular fixtures include type-aware Oxlint, Import Linter, Dependency Cruiser and Cargo metadata. Separate Python fixtures exercise native layers, forbidden imports and protected caller contracts. Each has a healthy control. A label is a distinct (fixture, engine, rule, path) tuple. A single import can cause multiple legitimate labels. The counts describe the selected detection checks. They do not estimate defect prevalence in production. Cargo metadata provides dependency facts. Lint Gate applies the directed crate policy. No other engine's unique rule is treated as redundant.

### Cases that changed the implementation

- **Missing Python package parent.** A synthetic package with external imports had a forbidden import in `orders/layer/gap/child/data.py`. With every initializer present, Import Linter reported ten files, five dependencies and one broken contract. Removing only `orders/layer/gap/__init__.py` left the import untouched. The native summary reported seven files and four dependencies, with the contract kept. The earlier verifier at `1902171532aea43e75637b92b3fc5ee39f88fb2d` accepted that second result. The corrected CLI replayed the same signed evidence and returned 1 for the proven violation and 2 for the incomplete package. It verifies all parent packages even when no source file directly occupies the gap.
- **Cargo scope.** An excluded member or a target redirected to another file could hide a Clippy finding. A required dependent sometimes emitted no compiler event after an upstream failure. The [native controls](../../tests/native/qualify.py) check the manifest inventory, target selection and explicit lint settings against the trusted base. An incomplete workspace stays incomplete even with valid violations in other targets.
- **Virtual workspace root.** A control at `4e504b3109a6cfcd2b4df647cb30278b07334ee7` reported `clippy::needless_bool` in `rust/src/lib.rs`. Removing the root `[package]` section and updating only the lockfile left the lint in place. Cargo listed just the healthy child package and the verifier accepted the run. The same signed records on the corrected CLI give 0 for the healthy root, 1 for the real finding, and 2 for the lost registration. A separate control verifies that registering a new ordinary member still expands coverage.
- **Type scope.** A candidate could relax settings in a file inherited from a trusted TypeScript project. Checking the top-level filename alone missed this. The same backend now reports both effective configurations and the root-file lists before one type-checking invocation. Tests include both a single project and sibling project references, missing types, disabled checks and diagnostics hidden by directives.
- **Feature-dependent Clippy.** With a real lint under `cfg(feature = "read_only")`, Cargo activated a default feature through `client`. Changing only the default list, or only the intermediate `client` definition, left the source unchanged. Both builds completed without the diagnostic. The verifier at `a31fd0bf67e1398fd2b77a43b04f8f6f49d0badb` accepted both. Replaying the same signed records on the candidate kept the healthy control at 0, the unchanged defect at 1 and returned 2 for both manifest edits. Reordering the same feature members remains valid.
- **TypeScript directive syntax.** The pinned backend accepted a reason after `// @ts-nocheck:` and recognized `//// @ts-ignore`. Both previously hid TS2322 in an otherwise valid receipt. Conversely, an explanatory `// @ts-check:` could restore coverage after a suppression. The same signed records now return 2 for both hidden cases and the exact native verdict for restored checking, including 0 for healthy code and 1 for the type defect.
- **Combined evidence.** The same control runs one real Ruff observation with small deterministic coverage, HTTP and adapter inputs. A clean record passes. Changed expectations and lower thresholds in the candidate leave the controlled failures blocking. A stale HTTP revision makes the entire result incomplete and retains the other confirmed failures. This verifies the evidence protocol and does not attest production test execution.

### Balancing scanner work

A measured intermediate release at `2bad229b2a7feb75ac55b04d1dc19c6d02c0c027` split the sorted files into four contiguous chunks. On Product Tree those chunks contained 464,483, 1,003,552, 577,050 and 455,629 bytes. Lint Gate itself ranged from 58,760 to 170,753 bytes per chunk. Parsing time depends on more than size, but fixed chunks left no way to share the remaining work.

We built the same source with only the worker dispatch changed. The caller and up to three other workers take one file at a time. Each worker fills an existing slot. The final traversal remains in path order. Duplication still runs serially. The independent experimental build and the corresponding checkout build at `a9eebc37eb686cee7cd72e978d7cc64169a06cc5` both had SHA-256 `132765233624d7b697c96c73a7afc34fb7f24950a4eeab2b2c29746aef4df71b`. The static build had SHA-256 `5d9f0cf8109f1b12e328184194d44b3d2ce2820cdb5f54898553725b83ee0dd6`.

The [worker comparison](measurements.md#scanner-worker-comparison) repeats the PR and scanner commands five times after the first sample, then swaps the binary arguments and repeats the experiment. Every pair required identical stdout and exit status. The queue won 96 of 120 warm pairs. All 12 warm wall medians fell. Product Tree’s one-file PR median fell from 2,856 to 1,542 ms across both orders, with a 4.7 MiB lower median RSS peak. Lint Gate’s median RSS peak rose by about 1 MiB. Python sample’s PR CPU and Rivet’s scan CPU rose slightly. These comparisons isolate scheduling, separately from the main tables against the original release.

On unprivileged Linux with CPU 0 in the allowed set, we also compared default, single-CPU and child-only process-limited execution. Every report on all four snapshots matched. The process limit applies only to the new CLI process. A privileged account could bypass it. A reproduction for the largest input follows.

```sh
(
  cd "$SNAPSHOTS/product-tree"
  set -- compare --root . --base-root . --explain
  "$AFTER" "$@" > "$LAB/default.json"
  taskset -c 0 "$AFTER" "$@" > "$LAB/single.json"
  prlimit --nproc=1:1 -- "$AFTER" "$@" > "$LAB/fallback.json"
  cmp "$LAB/default.json" "$LAB/single.json"
  cmp "$LAB/default.json" "$LAB/fallback.json"
)
```

## Host and methodology

Linux 6.18.64 x86-64, glibc 2.41, Intel Xeon Platinum 8370C, nine visible CPUs. CPython 3.14.11, Node 26.15.1, Rust 1.101.0, Git 2.56.1. Exact native versions and runner contracts are in [native-engines.md](../../docs/native-engines.md) and [the startup samples](results/startup.json). `rustc` and Clippy use the same Rust toolchain. The scanner uses at most four workers and serializes duplication analysis.

The host is shared and its one-minute load varied substantially. No other local builds or tests of this branch were run alongside its main timing series. The [independent repeat](measurements.md#independent-pr-repeat) uses the same builds, exact candidate trees and a fresh set of five warm pairs. [An earlier pair of runs](measurements.md#earlier-one-file-pr-measurements) used the same original binary and source comparison implementation at `4e504b3109a6cfcd2b4df647cb30278b07334ee7` (candidate binary SHA-256 `2ad38647d596647acfd6613d2e29ff29c8bf59183a057287aff830bc67582c25`). Between those runs and the final measurements, production changes were confined to Cargo registration and the separate Python collector. The [validation script](summary.py) verifies the same command, trees, edited file, whole report digest, verdict and detection across all four series. The first sample starts a fresh process. OS page caches were **not** dropped. Warm repeats still launch fresh commands. No compiler server or untrusted persistent scan cache is assumed. The first sample is excluded from all warm medians. Wall time is from a monotonic clock. CPU includes user and system time of waited-for descendants. The [Linux wait4 helper](wait4.c) avoids carrying the Python parent's peak RSS into individual commands. Per-command RSS is the high-water mark of the largest process, never the sum of concurrent processes. Aggregate phase CPU includes the Python coordinator. Aggregate peak is the maximum of measured commands in that phase. In the pre-exported project harness this excludes the coordinator, setup, version and test-signing process RSS. All individual timings, byte hashes and load averages are retained in the JSON. Sample counts are small and these measurements are not a latency guarantee.

## Reproduce locally

For a public-only run add `--project lint-gate --project rivet --project product-tree` to `scanner.py` and `pr.py`, and pass only those names to `native.py`. These runs produce a subset. Do not substitute that subset for the complete four-input comparison. The private sample requires independent access. Its one-file PR input is located by a file digest in the verified tree.

Use an unprivileged Linux account, trusted binaries and isolated, reviewed copies of these exact trees. Do not run these benchmarks against unreviewed sources. The harness executes real tools, including compilation. Give it a sandbox with no credentials, no outbound network and no shared writable dependencies. `BEFORE` and `AFTER` point to binaries built with `cargo build --offline --locked --release` on their respective commits. `SNAPSHOTS` contains clean repositories named `lint-gate`, `rivet`, `python-sample` and `product-tree`. `LAB` is a fresh private directory. `PYTHON_EXTRAS` is the read-only dependency directory. The toolchain, architecture utilities, Git and OpenSSL must be on the absolute trusted `PATH`. Use the same Python environment as Import Linter with Grimp 3.21 available for the independent module inventory. No command installs software.

```sh
set -eu
umask 077
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=3 RAYON_NUM_THREADS=3
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export LG_WAIT4="$LAB/lg-wait4"
cc -std=c17 -O2 -Wall -Wextra -Werror benchmarks/native/wait4.c -o "$LG_WAIT4"
mkdir "$LAB/fixtures"
python3.14 -I benchmarks/native/inputs.py --extras "$PYTHON_EXTRAS" --output "$LAB/inputs.json"
python3.14 -I tests/native/qualify.py --cli "$AFTER" --work "$LAB/fixtures"
python3.14 -I tests/native/mutations.py --cli "$AFTER" --clean-fixture "$LAB/fixtures/clean"

python3.14 benchmarks/native/scanner.py --before "$BEFORE" --after "$AFTER" \
  --snapshots "$SNAPSHOTS" --repeat 5 --output "$LAB/scanner.json"
python3.14 benchmarks/native/pr.py --before "$BEFORE" --after "$AFTER" \
  --snapshots "$SNAPSHOTS" --repeat 3 --output "$LAB/pr.json"
python3.14 benchmarks/native/native.py --cli "$AFTER" --before "$BEFORE" \
  --snapshots "$SNAPSHOTS" --work "$LAB/projects" --extras "$PYTHON_EXTRAS" \
  --repeat 3 lint-gate rivet python-sample product-tree
python3.14 benchmarks/native/typed.py --cli "$AFTER" --snapshots "$SNAPSHOTS" \
  --output "$LAB/typed.json"
python3.14 benchmarks/native/python_graph.py --cli "$AFTER" --snapshots "$SNAPSHOTS" \
  --output "$LAB/python_graph.json"
python3.14 benchmarks/native/seeds.py --before "$BEFORE" --cli "$AFTER" \
  --fixtures "$LAB/fixtures" --repeat 3 --output "$LAB/seeds.json"
python3.14 benchmarks/native/startup.py --clean-fixture "$LAB/fixtures/clean" \
  --repeat 5 --output "$LAB/startup.json"
python3.14 benchmarks/native/pr.py --before "$BEFORE" --after "$AFTER" \
  --snapshots "$SNAPSHOTS" --repeat 5 --output "$LAB/pr_repeat.json"
python3.14 benchmarks/native/summary.py --check
```

`summary.py --check` regenerates the checked-in tables in memory and rejects any mismatch. The native project samples live at `$LAB/projects/PROJECT/samples.json`. Only use the aggregate data from those files when sharing results. Retain the ephemeral test receipts and keys privately until local replay is complete. For the historical protected-input comparison, use the matching older fixtures and run `python3.14 benchmarks/native/replay.py --before "$OLD" --after "$BATCHED" --fixtures "$HISTORICAL_FIXTURES" --repeat 5 --output "$LAB/replay.json"`.
