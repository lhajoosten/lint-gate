# Evidence from the local CLI tests

The measured Rust source extends from `d13555373562bb9f8718069c3e6bc600db6aabda` to `d1adb706e9333de93438766ad834d29874e893e8`. The [changed-line data](results/added.json) covers every added executable line reported by LLVM under `src`, including edits in the existing GitHub, Source, scanner, coverage and contract paths. The [module report](results/coverage.txt) covers whole files in the new verifier, committed reader and optimized scanner, including unmodified lines. These populations differ. [changed.py](changed.py) checks file contents against the measured commit and joins the zero-context Git diff to the LCOV export. It refuses to omit a changed file with no trace.

| Changed code | Covered executable lines | Taken branch outcomes |
| --- | ---: | ---: |
| Changed Rust production lines | 3,074 / 3,092 (99.42%) | 958 / 996 (96.18%) |
| New verifier | 2,472 / 2,482 (99.60%) | 799 / 822 (97.20%) |
| Signatures and evidence binding | 103 / 103 (100.00%) | 50 / 50 (100.00%) |
| Trusted plan | 365 / 367 (99.46%) | 128 / 130 (98.46%) |
| Template expansion | 148 / 148 (100.00%) | 49 / 50 (98.00%) |
| Clippy manifest review | 82 / 82 (100.00%) | 28 / 28 (100.00%) |
| TypeScript project verification | 137 / 137 (100.00%) | 62 / 62 (100.00%) |
| Committed Git reader | 199 / 203 (98.03%) | 53 / 56 (94.64%) |
| Changed scanner and memoization | 156 / 157 (99.36%) | 27 / 30 (90.00%) |

Rows below the first are overlapping subsets. The whole-module run covered 3,120 / 3,172 lines (98.36%) and 931 / 964 branch outcomes (96.58%). The target of 100% line coverage was met for the signature verifier, template expansion, manifest review and TypeScript project checks. The complete Rust change still has uncovered lines. The gaps include process and filesystem errors, Tree-sitter initialization failure, internal variant guards and paths rejected by earlier validation. The raw report lists the missed lines and partial branches per file. No coverage filter or threshold was relaxed.

The candidate ID above records the original local run. For a public checkout use `2db096bf2a45e72869b07c14f47ac4f429be4f40` as `CANDIDATE`. All files under `src` used for line instrumentation and the worker are byte-identical.

## What ran

- A locked release build, format check and Clippy on all targets with warnings denied. The debug and release test suites each reported 139 passing Rust tests and completed the separate GitHub Action fixture. Seven architecture tests and three Source tests return early without the exact 17.3.8 Dependency Cruiser installation. They are **not** evidence of legacy binary compatibility. An independent failure-injection test checks that a mismatched version, truncated JSON and a missing summary all return 2.
- The 35 check command cases and 11 Source tests also ran with Git 2.47.3. The same three conditional Source cases apply. This exercises the plain `ls-tree` and `cat-file --batch` implementation on a Git release that does not support the previous object-mode atom.
- All 18 real fixture groups through [qualify.py](../../tests/native/qualify.py) on the candidate release, with independent checks of raw observations. The [mutation suite](../../tests/native/mutations.py) modified and re-signed 286 malformed or inconsistent engine records. Every case returned incomplete with an engine diagnostic in the release build and with instrumentation. The instrumented binary also reproduced 57 signed fixture reports and all four project reports by equality of the complete parsed JSON values. These are isolated test signatures. They confer no authority on a production runner.
- [Independent Linux failure checks](failures.py) applied a 256 KiB output file limit to the child CLI alone. A valid signed HTTP JSON report with trailing whitespace and a Source comparison with an unrelated large blob both passed without the limit. Each returned 2 on a failed write. A completed Ruff job remained visible. A Rust 2021 `[project]` workspace passed with the full inventory. A standalone package that omitted its nested child did not. Both rejected a separately re-signed missing root. These two extra inventory cases are outside the 286-record suite.
- Twelve offline worker tests, 18 Source adapter tests with local substitutes for network calls, the runtime and conversation installer fixtures, the missing-lockfile and local link-escape cases in the candidate installer, plus [notice validation](../../docs/image-notices.md). Python formatting, Ruff and ty were checked on the worker, notice generator, fixtures and benchmark scripts. The Docker-backed installation and image tests could not run here. Python and Node tests are counted separately from Rust coverage.
- Full CLI reports matched between the original release, the new release and the instrumented build on `source-scan --root . --base BASE --head CANDIDATE`. All 49 selected Rust files in the candidate passed. The default worker pool, single-CPU mode and restricted-process fallback produced byte-identical reports on all four dataset trees.

Run the additional checks using the same offline Python environment as Import Linter. The type checker must be able to import Grimp 3.21.

```sh
files="scripts/collect-native.py scripts/distribution-notices.py tests/native benchmarks/native"
ruff format --check $files
ruff check $files
ty check --python "$PYTHON_ENV" --extra-search-path "$PYTHON_EXTRAS" $files
python3.14 -I tests/native/collector.py
python3.14 benchmarks/native/failures.py --cli "$AFTER" --fixture "$LAB/fixtures/combined-evidence"
python3.14 -I scripts/distribution-notices.py
node --test integrations/source/*.test.ts
```

## Collector coverage

[Coverage.py 7.18.0](https://coverage.readthedocs.io/en/7.18.0/) measured the unsigned producer separately on CPython 3.14.11. The twelve worker tests and CLI exercises reached all 277 statements and all 72 branch outcomes, with zero excluded lines. The [collector report](results/worker-coverage.json) preserves executed and missing line numbers, arcs and exclusion counts. This measures the Python coordinator. The native tools run in separate processes. The ESLint path covers the fixed argument list and missing-tool tests only.

For reproduction, use an isolated environment with Coverage.py already installed and the [reviewed fixtures](README.md#reproduce-locally). Keep its data and the worker outputs outside the repository. Start with a new `COVERAGE_FILE`. No coverage exclusions or configuration changes are required.

```sh
export COVERAGE_FILE="$LAB/collector-coverage"
worker_coverage() {
  python3.14 -I -m coverage run --branch --include='*/scripts/collect-native.py' --append "$@"
}
worker_coverage tests/native/collector.py
collect_case() {
  sample=$1
  shift
  directory="$LAB/fixtures/$sample"
  worker_coverage scripts/collect-native.py --repo "$directory/repo" \
    --plan "$directory/plan.json" \
    --runner-sha256 "$(jq -er .plan.runner_sha256 "$directory/plan.json")" "$@"
}
collect_case clean > "$LAB/clean.json"
collect_case ts-ref --only oxlint > "$LAB/ts-ref.json"
collect_case native-python > "$LAB/native-python.json"
collect_case native-protected --only import-linter > "$LAB/native-protected.json"
( unset CARGO_HOME
  collect_case combined-evidence --tests "$LAB/fixtures/combined-evidence/proofs"
) > "$LAB/combined.json"
rc=0
collect_case clean --only unexpected > "$LAB/bad.json" || rc=$?
test "$rc" = 2 && test ! -s "$LAB/bad.json"
python3.14 -I -m coverage report --show-missing
python3.14 -I -m coverage json -o "$LAB/worker.json"
```

## How to reproduce Rust instrumentation

Use an isolated checkout with the same compiler, matching `llvm-tools`, a private output directory and the reviewed [offline test inputs](README.md#reproduce-locally). Compile and run integration tests normally first. The CLI itself is the coverage target. The test harness executables are not instrumented. The local Rust 1.101.0 branch option is experimental. This session enabled it only for the test CLI using a crate-scoped environment variable. Release and ordinary CI builds use no experimental flags.

```sh
set -eu
mkdir "$LAB/profiles"
cargo test --locked --offline --tests --no-run --message-format json > "$LAB/programs.jsonl"
export LLVM_PROFILE_FILE="$LAB/profiles/%m.profraw"
RUSTC_BOOTSTRAP=lint_gate cargo rustc --locked --offline --bin lint-gate -- \
  -C instrument-coverage -Z coverage-options=branch
cp target/debug/lint-gate "$LAB/covered"
jq -r 'select(.reason=="compiler-artifact" and (.target.kind | index("test")) and .executable) | .executable' \
  "$LAB/programs.jsonl" > "$LAB/tests"
while IFS= read -r program; do
  "$program"
done < "$LAB/tests"
cargo build --offline --locked
```

The GitHub Action test program also supports a `LINT_GATE_BIN` override for testing the instrumented CLI after restoring the development binary. With the same profile directory, replay the signed fixture and project receipts using `$LAB/covered check`. Compare the complete JSON to the saved release report. Use `--explain` for the qualification fixtures and omit it for the project samples. Run [the mutation suite](../../tests/native/mutations.py), the [type-aware probe](typed.py), the [Linux failure checks](failures.py), the [worker checks](README.md#balancing-scanner-work) and the actual branch comparison with that binary. Use a fresh directory for each build. Private fixture keys, full project transcripts and raw profiles stay outside the repository.

```sh
unset LLVM_PROFILE_FILE
llvm-profdata merge -sparse "$LAB/profiles/"*.profraw -o "$LAB/merged.profdata"
llvm-cov report "$LAB/covered" --instr-profile="$LAB/merged.profdata" \
  src/committed.rs src/check/*.rs src/check/cargo/*.rs src/check/import_linter/*.rs \
  src/scan.rs src/scan/memo.rs
llvm-cov export "$LAB/covered" --instr-profile="$LAB/merged.profdata" \
  --format=lcov -skip-functions src > "$LAB/changed.lcov"
python3.14 -I benchmarks/native/changed.py --base "$BASE" --candidate "$CANDIDATE" \
  --lcov "$LAB/changed.lcov" --output "$LAB/changed.json"
```

The LCOV file contains absolute local source paths, so its digest identifies this run only. A second checkout can differ in hash without differing in coverage. Compiler changes can change the set of executable lines and branch sites. No release thresholds, exemptions or consumer policies were edited to obtain these data.
