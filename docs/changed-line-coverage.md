# Changed-line coverage

This optional gate consumes an LCOV tracefile created by your own test job; it never runs tests. The base must be an ancestor of the candidate (use the current PR merge commit when the branch has diverged). The base commit must contain `.lint-gate-coverage.json`, for example:

```json
{"mode":"strict","minimum":75,"include":["src/**/*.ts"],"exclude":["src/generated/**"]}
```

`minimum` is an integer percentage from 0 to 100. `mode` is `strict` or `report-only`; the latter reports but does not fail on a low percentage. Include and exclude are glob patterns relative to the repository root. The policy is read from the exact base commit, so a candidate's edits cannot relax its own gate. Merge the policy before enabling the gate. The existing source-only Action requires no coverage or test job.

The producer must test the exact candidate commit, record its full commit ID with the report, include zero-hit files and lines, and emit an `SF` record for every selected changed source file, even when no lines ran. `DA` records define instrumented lines; changed comments and other uninstrumented lines are outside the denominator. The gate combines repeated suite records by path and line and considers a line covered if any suite hit it. It reports not applicable when no instrumented candidate lines changed. Deleted files are ignored; excluded changed files are listed. Missing reports, missing selected files, invalid paths or lines, unavailable revisions and a recorded revision mismatch yield incomplete (exit 2); a strict threshold failure yields exit 1. Source paths must be UTF-8 and repository-relative after removing the optional literal `--source-prefix` (include the trailing slash in the prefix). Ensure any generated sources, remapping, and instrumentation settings match the checked-out candidate; the revision field is producer evidence, not an attestation of test integrity.

## One quality gate

Use `gate` for a single exit code and JSON report covering configured complexity, duplication, architecture and changed-line coverage checks. It reads committed source from the two revisions, ignoring working tree edits. Both policies and the baseline come from the base. The report keeps the source findings and adds `gate.status`, `gate.source` and `gate.coverage`. Incomplete analysis takes precedence over blocking results. A coverage result of `not_applicable` leaves the source verdict in effect. The optional architecture engine must be available to the native CLI through `LINT_GATE_DEPCRUISE`. For package resolution, install dependencies in the candidate checkout’s root `node_modules` and keep other untracked files, including LCOV, outside the checkout. Only a checkout at the exact candidate with no other changes supplies dependencies. Otherwise the engine uses committed files only. The signed container does not include Node.

```sh
lint-gate gate --root . --base "$BASE_SHA" --candidate "$CANDIDATE_SHA" \
  --evidence-revision "$(cat coverage.revision)" --lcov lcov.info
```

For the thin reusable workflow, upload `lcov.info` and `coverage.revision` at the root of one artifact from the test job. Write the tested merge SHA with `git rev-parse HEAD > coverage.revision`. In the example consumer workflow, keep the exact release SHA and add `needs: tests` to the lint job. Include these inputs under its `with` block.

```yaml
comment: true
coverage-artifact: test-coverage
```

Use `coverage-prefix` for absolute LCOV paths. The artifact stays outside the checkout and is mounted read-only. Missing artifacts or required files fail the job. The installer requires both policies on the base before enabling this input. The workflow invokes `gate --github` with the current PR base and a clean merge checkout. It writes one combined outcome, a report path, a summary and missed-line annotations. The optional `--comment` updates the workflow comment. The independent GitHub App scanner remains source-only.

## Standalone coverage

For a local run, fetch both full commits and run:

```sh
lint-gate coverage --root . --base "$BASE_SHA" --candidate "$CANDIDATE_SHA" \
  --evidence-revision "$(cat coverage.revision)" --lcov coverage.lcov
```

The separate Action can be used after the consumer produces the report. This example checks out the PR merge commit and records its revision at test time. Replace the test command with your producer and pin the released Action ref according to your policy.

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- id: tests
  shell: bash
  run: |
    echo "revision=$(git rev-parse HEAD)" >> "$GITHUB_OUTPUT"
    node --test --experimental-test-coverage '--test-coverage-include=src/**' --test-reporter=lcov > "$RUNNER_TEMP/coverage.lcov"
- uses: lhajoosten/lint-gate/coverage@<released-ref>
  with:
    base: ${{ github.event.pull_request.base.sha }}
    candidate: ${{ github.sha }}
    evidence-revision: ${{ steps.tests.outputs.revision }}
    lcov: ${{ runner.temp }}/coverage.lcov
```

On a pull request the Action requires the event base SHA and the candidate must be checked-out HEAD. It emits a JSON report, a summary, and annotations for missed lines. CI should protect its workflow and evidence transport; a candidate-controlled test job can falsify its evidence.

To reproduce a real producer example, use Node 26 and run `cargo build --locked && tests/fixtures/coverage/rehearse.sh target/debug/lint-gate`. The fixture produces LCOV with Node's test runner, compares two commits under the base policy, and reports 3/4 with line 3 missed.
