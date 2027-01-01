# lint-gate

![Lint Gate checks syntax trees and architecture rules to pass or block changes.](docs/assets/lint-gate-header.webp)

Lint Gate checks proposed changes against the policy on the base branch. Reviewers see which functions exceed the project's limits and which changes introduced new findings. The same Tree-sitter scanner runs locally and in CI.

Use `"mode": "strict"` to block errors. Warnings and informational findings alone pass. If the scanner cannot verify the comparison, the required check fails. Make the check mandatory in branch protection after verifying a clean PR and a deliberate violation.

[Browse saved check reports in the optional terminal viewer](docs/tui.md)

[Release workflow](https://source.tanstack.com/@lhajoosten/rolling-release/blob/708f7d540a9614c2ec0f301c0422f4cb074b310d/docs/source-self-consumer.md) | [Docker Hub versions](https://hub.docker.com/r/lhajoosten/lint-gate/tags) | [Source releases](https://source.tanstack.com/@lhajoosten/lint-gate/releases)

## Stable and release candidate

**Stable v0.11.1 remains unchanged.** [v1.0.0-rc.3](https://source.tanstack.com/@lhajoosten/lint-gate/releases/tag/v1.0.0-rc.3) is the published release candidate. It removes C++ and header analysis; [migrate explicit C++ settings](#migrating-c-policies) and retain independent C++ checks before upgrading. It retains the Source cancellation correction from [#187](https://source.tanstack.com/@lhajoosten/lint-gate/pull/187) and includes [native cancellation and reconnect recovery](https://source.tanstack.com/@lhajoosten/lint-gate/pull/190). RC3 recovers recorded Azure Verify attempts cancelled before execution and observable Source runs after a trusted observer reconnects. A separate trusted writer posts per-run results; the required gate remains independently authoritative. Recovery was tested against native canary records; hosted RC3 comment delivery is not yet fully qualified. See [run discussions](docs/run-discussions.md#native-canary-qualification).

Install RC3 from Source with Rust 1.88 or newer, Git and a C compiler, in a separate install directory:

```sh
cargo install --locked --git https://source.tanstack.com/@lhajoosten/lint-gate.git \
  --tag v1.0.0-rc.3 --root "$HOME/.local/lint-gate-rc" lint-gate
"$HOME/.local/lint-gate-rc/bin/lint-gate" --version
```

For Linux amd64, use the verified RC3 image by its immutable digest:

```sh
export LINT_GATE_IMAGE=docker.io/lhajoosten/lint-gate@sha256:67e579f7a84d9bbe2c56f56a6e9523efcbed70b6005813d6d489c28bd1d16635
docker pull --platform linux/amd64 "$LINT_GATE_IMAGE"
docker run --rm --network none "$LINT_GATE_IMAGE" --version
```

Expect `lint-gate 1.0.0-rc.3`. Never substitute a floating tag; consult the [Source releases](https://source.tanstack.com/@lhajoosten/lint-gate/releases) and [Docker Hub tags](https://hub.docker.com/r/lhajoosten/lint-gate/tags) before changing any protected pin. The exact predecessor scanner and its required coverage should remain pinned until the consumer's policy is independently qualified.

<a id="try-v100-rc1"></a>
<a id="try-v100-rc2"></a>
<a id="try-v100-rc3"></a>

[Architecture diagram](docs/architecture-diagram.md).

## License

Lint Gate is available under the [MIT License](LICENSE). See the [licensing scope](LICENSING.md) and [third-party attribution](NOTICE).

## Combined checks and architecture profiles

The opt-in [combined check](docs/lint-gate-2.md) runs the existing comparison and verifies signed results from [pinned native tools](docs/native-engines.md). Preview the effective policy with `lint-gate check --root . --base "$BASE" --candidate "$HEAD" --plan`. Only a full check with trusted evidence can pass a required gate. Existing provider commands remain available.

See the [local benchmark](benchmarks/native/README.md), [qualification roadmap](docs/lint-gate-2-roadmap.md), [image notices](docs/image-notices.md) and [C++ migration](#migrating-c-policies) before changing any required check.

## RC provider quick start

Commit a policy on the trusted base before enabling enforcement. For example, save this as `.lint-gate/policy.json`.

```json
{"mode":"strict","limits":{"rust":12,"typescript":12,"python":12}}
```

These examples run the read-only source comparison. Exit 0 passes, 1 blocks and 2 means analysis could not complete. Set `LINT_GATE_IMAGE` to the verified digest shown above; the required workflow must validate the full `docker.io/lhajoosten/lint-gate@sha256:<64 lowercase hex digits>` reference. Keep that value and the required workflow outside PR control. Use a fresh full clone with a local `.git/objects` directory on a Linux amd64 runner with Docker. A temporary Git directory stores the reproduced merge while the checkout stays read-only. The [combined gate](docs/lint-gate-2.md) additionally requires trusted native and test evidence.

### GitHub Actions

Set the repository variable `LINT_GATE_IMAGE`. Save this read-only example in `.github/workflows/lint-gate.yml`. A PR can propose edits to a regular workflow. Enforce the comparison through an independently governed required workflow or trusted verifier.

```yaml
name: Lint Gate
on: pull_request
permissions:
  contents: read
jobs:
  scan:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683
        with:
          fetch-depth: 0
          persist-credentials: false
      - env:
          IMAGE: ${{ vars.LINT_GATE_IMAGE }}
          BASE: ${{ github.event.pull_request.base.sha }}
          HEAD_SHA: ${{ github.event.pull_request.head.sha }}
        run: |
          set -euo pipefail
          [[ "$IMAGE" =~ ^docker.io/lhajoosten/lint-gate@sha256:[0-9a-f]{64}$ ]]
          docker run --rm --network none --read-only --tmpfs /tmp \
            --user "$(id -u):$(id -g)" -v "$PWD:/workspace:ro" \
            --entrypoint /bin/sh "$IMAGE" -ec '
              git init -q /tmp/comparison
              echo /workspace/.git/objects > /tmp/comparison/.git/objects/info/alternates
              exec lint-gate source-scan --root /tmp/comparison --base "$1" --head "$2"
            ' sh "$BASE" "$HEAD_SHA"
```

For automatic discussions, the tested setup uses an owner-restricted, default-branch `pull_request_target` verifier with checks write access and a separate `workflow_run` observer with Actions and checks read access and PR write access. Reject unexpected actors, forks and refs. Never run candidate code with these grants. A startup refusal may leave no completion event.

### Azure Repos and Pipelines

Set an automatic, blocking **Build Validation** policy on the target branch. Azure Repos uses branch policies for PR triggers. Require a reviewed template on the agent pool and keep the image pin in trusted configuration. Use these steps in that template for a synthetic merge whose first parent is the target and second parent is the PR head.

```yaml
steps:
  - checkout: self
    fetchDepth: 0
    persistCredentials: false
  - bash: |
      set -euo pipefail
      test "$BUILD_REASON" = PullRequest
      test "$BUILD_SOURCEBRANCH" = "refs/pull/$SYSTEM_PULLREQUEST_PULLREQUESTID/merge"
      test "$(git rev-parse HEAD)" = "$BUILD_SOURCEVERSION"
      base=$(git rev-parse HEAD^1)
      head=$SYSTEM_PULLREQUEST_SOURCECOMMITID
      test "$(git show -s --format=%P HEAD)" = "$base $head"
      [[ "$LINT_GATE_IMAGE" =~ ^docker.io/lhajoosten/lint-gate@sha256:[0-9a-f]{64}$ ]]
      docker run --rm --network none --read-only --tmpfs /tmp \
        --user "$(id -u):$(id -g)" -v "$PWD:/workspace:ro" \
        --entrypoint /bin/sh "$LINT_GATE_IMAGE" -ec '
          git init -q /tmp/comparison
          echo /workspace/.git/objects > /tmp/comparison/.git/objects/info/alternates
          exec lint-gate source-scan --root /tmp/comparison --base "$1" --head "$2"
        ' sh "$base" "$head"
```

Only the protected writer needs the project Build Service's **Contribute to pull requests** permission on this repository. The verified template posts a result per build and iteration, reusing the same thread on replay. A cancellation before the job runs needs a separate authenticated completion observer.

### TanStack Source

Install [native-check.ts](examples/source/native-check.ts) as an admin-managed hidden workflow with the verified image digest. Require `hidden:lint-gate/scan`, up-to-date branches and no skipped passes. From a reviewed Lint Gate checkout, render a pinned workflow for the administrator to install. Run the final comparison in the consumer checkout with the exact base and head SHAs from the PR.

```bash
set -euo pipefail
[[ "$LINT_GATE_IMAGE" =~ ^docker.io/lhajoosten/lint-gate@sha256:[0-9a-f]{64}$ ]]
sed "s|registry.example.invalid/lint-gate@sha256:0\{64\}|$LINT_GATE_IMAGE|" \
  examples/source/native-check.ts > lint-gate.ts
grep -F "image: '$LINT_GATE_IMAGE'" lint-gate.ts
```

Reproduce the same comparison locally.

```sh
"$HOME/.local/lint-gate-rc/bin/lint-gate" source-scan --root "$PWD" \
  --base "${LINT_GATE_BASE:?missing base}" --head "${LINT_GATE_HEAD:?missing head}"
```

Enforcement is automatic. Discussions use a separate protected, manually dispatched writer with `comment: 'any-pr'` restricted by the implementation to the intended PR. A [connected local observer](docs/run-discussions.md#source-completion-signals) can trigger this writer when PR checks change. It verifies the run, independently rescans the exact revisions when applicable and checks delivery receipts. This requires an active trusted session. Hidden workflows cannot write. The protected job token returned HTTP 403 for hidden run listings, run details and discussion history, so scheduling this writer cannot safely automate reconciliation.

See [run discussions](docs/run-discussions.md) for the adapter contracts. The examples above grant no comment permissions. Required checks remain authoritative.


## Existing integrations

| Provider | Required check | Authentication |
| --- | --- | --- |
| TanStack Source | Admin-managed `hidden:lint-gate/scan` | Native CI checkout. No app key for enforcement. |
| GitHub Actions | Reusable workflow, usually `lint / scan` | Read access for the scan. Optional PR write permission for summaries. |

### Existing Source setup

Install the scanner from a reviewed commit with `cargo install --locked --path .`. Keep the scanner and policy outside the proposed changes. In a clean, full-history checkout, reproduce the comparison using the base and head SHAs from the Source run.

```sh
lint-gate source-scan --root "$PWD" --base "$LINT_GATE_BASE" --head "$LINT_GATE_HEAD"
```

[Configure the hidden workflow](docs/source-integration.md) as an administrator. Verify the observed check name before requiring it on `main`. Architecture rules also require the pinned dependency analysis tooling. Only the optional advisory app needs a separate service to verify and publish feedback.

### Earlier GitHub reusable workflow

The bundled example pins v0.8.0 and does not install this RC. Copy the two files from [the consumer template](examples/consumer) into the same paths in your repository. Keep your existing policy and baseline if you already use Lint Gate.

1. [`.github/workflows/lint-gate.yml`](examples/consumer/.github/workflows/lint-gate.yml) calls the shared workflow at a full release SHA. It verifies and runs the matching signed image. No image digest, App installation or repository secret is required.
2. [`.lint-gate/policy.json`](examples/consumer/.lint-gate/policy.json) starts in `report-only` mode. Review the findings before switching to `strict` or [adopting a baseline](#adopt-the-gate).

If the base branch has no policy, the installation PR validates the proposed policy. Subsequent PRs scan the merge checkout with the policy and baseline from the base branch. Require the observed `lint / scan` check if it should block merges.

The template requests `pull-requests: write` to post one summary per run from `github-actions[bot]` on same-repository PRs. For read-only scans, remove that permission and the `with` block. Fork scans receive no token inside the container. A failed comment leaves the scan result intact.

To update or roll back, change the SHA after `@` and its version comment together in a PR. Choose a [published release](https://github.com/lhajoosten/lint-gate/releases) that includes the workflow and has a [verified container](docs/marketplace-release.md#container-publication). The workflow records the verified digest, release commit and PR revisions in the job summary.

## Run the container in CI

Use the Linux amd64 image from a [verified release](docs/marketplace-release.md#container-publication). Substitute the published digest before running this example. The scanner reads the checkout and exits with the same status as the local CLI.

```sh
docker run --rm --network none --read-only --tmpfs /tmp \
  --user "$(id -u):$(id -g)" -v "$PWD:/workspace:ro" \
  docker.io/lhajoosten/lint-gate@sha256:REPLACE_WITH_VERIFIED_DIGEST scan --format text
```

For pull requests, copy [the container workflow](examples/container.yml) into `.github/workflows/`, pin the image digest, and commit a policy on the base branch first. It runs `github-scan --comment` on a clean PR merge checkout using the trusted base policy. The built-in workflow token publishes one **github-actions[bot]** comment per run with the outcome, counts, up to ten findings and a link to the run. The comment separates introduced, worsened, improved, fixed, removed and unchanged findings. A missing comparison is marked unavailable. No App installation or private key is needed. A later attempt of the same run updates its own result. Earlier runs and legacy summaries remain visible. Serialize delivery per PR as shown to avoid duplicate creates. See [run discussions](docs/run-discussions.md) for the trust boundary and limitations.

Forks scan without a token. Closed or outdated PRs and dirty checkouts receive no comment. A denied comment produces a warning and leaves the gate result intact. To run read-only, remove the write permission and token, and omit `--comment`. Use the [App publisher](docs/github-app-check.md) for a dedicated identity, inline review threads or cross-fork feedback. The image includes Git and the Rust scanner. Use the existing architecture-enabled workflow for the optional Node.js engine.

## Migrating C++ policies

The release candidate removes opt-in C++ and header analysis. Keep the v0.11.1 scanner pinned until a separate reviewed C++ check protects those files. Remove C++ limits, severities and matching baseline entries together. Explicit C++ settings fail validation with exit 2. Rust, TypeScript, TSX and Python keep their scoring versions.

## Run locally

Build the CLI with Rust 1.88 or newer and a C compiler. The resulting binary bundles the grammars and scans source directly.

```sh
cargo install --path . --locked
lint-gate scan --root /path/to/project
```

For a concise local report, use `lint-gate scan --root /path/to/project --format text`. JSON remains the default; both formats use the same exit codes. For example:

```text
src/example.ts:4:1: blocking cyclomatic-complexity: score 14, limit 12 (example)
blocked: 1 file(s) scanned, 0 skipped
```

Create `.lint-gate/policy.json` at the source root. Lint Gate falls back to the legacy `.lint-action.json` when the new policy is absent. This example reports findings without enforcing the limits.

```json
{
  "mode": "report-only",
  "include": ["src/**", "scripts/**"],
  "exclude": ["**/generated/**", "**/node_modules/**"]
}
```

Optionally set `"callable_line_limits": {"rust": 50, "typescript": 50, "tsx": 50, "python": 50}` to report long callable bodies; this map independently selects languages and has no default. See the [counting contract](docs/rules/callable-lines.md) before choosing limits.

Two more optional maps set maximum control-flow depth and parameter count. For example, `"nesting_limits": {"rust": 3, "python": 3}` and `"parameter_limits": {"typescript": 5, "tsx": 5}` enable those checks only for the listed languages. Use `nesting-depth` and `parameter-count` in `severities`. See [nesting and parameters](docs/rules/callable-lines.md#nesting-and-parameters) for the counting rules.

Both complexity rules default to a limit of **12**. Omitting `limits` enables cyclomatic complexity in Rust, TypeScript, TSX and Python. If supplied, `limits` selects the enabled languages and gives their cyclomatic limits. Cognitive complexity runs for enabled TypeScript and TSX. Set `cognitive_limits` to override either cognitive limit independently. To enable Python cognitive complexity, set `cognitive_limits.python` alongside `limits.python`; omitting it leaves Python cognitive analysis disabled.

Set `severities` to override enforcement per stable rule ID. `pass` disables the rule, `warn` reports findings without blocking or using baseline exceptions, and `error` follows the configured mode. Missing entries retain the existing mode behavior, and severity does not enable a rule that is otherwise inactive.

```json
{
  "mode": "strict",
  "limits": {"typescript": 10},
  "severities": {"cyclomatic-complexity": "error", "cognitive-complexity": "warn"}
}
```

```json
{
  "mode": "report-only",
  "limits": {"typescript": 10, "tsx": 12},
  "cognitive_limits": {"typescript": 15}
}
```

TypeScript uses limits 10 and 15 in this example. TSX uses 12 for both rules. Selectable extensions are `.rs`, `.ts`, `.mts`, `.cts`, `.tsx`, `.py`, and `.pyi`. See the [mixed-language policy](examples/mixed-language-policy.json). Complexity limits must be positive integers, and a score equal to its complexity limit passes. `include` defaults to all paths and `exclude` defaults to empty. Globs are relative to the source root and use slash separators. Exclusions take precedence. The scanner prunes excluded directories and Git metadata, skips symlinks and unselected files it encounters, and reads up to 4 MiB per regular UTF-8 source file. A selection must include at least one source file.

Set `"allow_empty": true` in the repository policy to let whole-repository scans succeed with zero files selected. This lets the reusable workflow run on every pull request and push while the repository is waiting for its first source files. A clean empty scan has zero files and zero findings. Explicit path selections still require a matching source file, and invalid policy or source errors still fail.

To compare TypeScript and TSX for source duplication, add `"duplication": {}` to the policy. It uses a minimum of 50 shared syntax tokens by default. See the [source duplication rule](docs/rules/source-duplication.md) for matching and rollout details.

Set `"finally_exit": true` to report `return`, `break`, or `continue` when the statement leaves a `finally` block in TypeScript, TSX or Python. Start with `"severities": {"finally-exit": "warn"}` to review existing findings. Each finding points at the transfer and explains which pending outcome it can discard. [Finally exit rule](docs/rules/finally-exit.md)

Set `"empty_handler": true` to report empty TypeScript/TSX catches and Python bare or `Exception` handlers containing only `pass` or `...`. Findings are advisory by default; opt into enforcement with `"severities": {"empty-handler": "error"}`. [Empty exception handler rule](docs/rules/empty-handler.md)

Architecture checks are an optional dependency-cruiser integration for JavaScript and TypeScript. Configure native declarative boundary rules and install the pinned engine before scanning. [Architecture checks](docs/rules/architecture.md)

Use `--config /path/to/policy.json` to select another policy. To scan specific files or directories within the configured selection, pass their root-relative paths after `--`.

## Adopt the gate

| Mode | Behavior for qualifying findings |
| --- | --- |
| `report-only` | Reports the finding and allows the run to pass |
| `strict` | Blocks the run |
| `baseline` | Allows an existing exception when its identity is unique and its score is at or below the recorded score |

Generate a baseline explicitly after reviewing the report. A successful generation writes JSON to stdout. Keep the checked-in baseline intact if generation fails.

Baseline generation records new exceptions for error rules, including in report-only mode. It carries forward existing exceptions for rules set to `warn` or `pass` from the baseline beside the policy file.

```sh
lint-gate baseline > .lint-gate/baseline.json.new &&
  mv .lint-gate/baseline.json.new .lint-gate/baseline.json
```

Set `mode` to `baseline` and check the policy and baseline into the base branch. The CLI reads `.lint-gate/baseline.json` with the new policy and `.lint-action-baseline.json` beside a legacy policy. Use `--baseline` to override the path. Move both files together when migrating. A complexity baseline entry records the rule ID, path, language, and qualified callable identity without line numbers. Entries from earlier versions that omit the rule ID apply to cyclomatic complexity. Moving to another path or named scope, changing the callable identity, or introducing ambiguous names prevents a waiver. A directly returned callable uses a return-site identity within its enclosing scope. Other unbound anonymous callables are reported and cannot inherit waivers. Only unique, over-limit callables with stable identities are included when generating a baseline. Remove stale entries during deliberate baseline review.

On a passing PR in baseline mode, the job summary and maintained comments suggest how many accepted scores to lower and how many exceptions to remove. Only matched, previously baselined improvements and fixes count. Ambiguous identities, unmatched deletions, incomplete comparisons and blocked scans produce no suggestions for those changes. The same counts appear in `compare --explain` under `comparison.baseline_advice` when applicable. Run the review command from the scan root with the same trusted policy and baseline. Its patch covers the full tree and may include other stale exceptions.

After an accepted finding improves, preview safe reductions with `lint-gate baseline-review --root /path/to/project`. It requires the existing baseline and a complete successful scan under the selected policy. The command writes a deterministic RFC 6902 JSON Patch to stdout, leaves the baseline file untouched, and explains preserved entries on stderr. An empty array (`[]`) means there are no safe changes. Review and apply the patch explicitly before committing the baseline. The command preserves new, worsened, inactive, excluded, or ambiguous exceptions, along with exceptions for rules set to `warn` or `pass`.

Use `lint-gate validate --root /path/to/project` to check candidate policy and its baseline separately from enforcement.

## Add to a workflow

For an independent check on GitHub-hosted Ubuntu, put this caller in `.github/workflows/source-complexity.yml`. Replace the reference with a reviewed full commit SHA containing the reusable workflow. Choose the triggers for your repository and check in `.lint-gate/policy.json` with `"mode": "report-only"` for advisory onboarding.

```yaml
name: Source complexity

on:
  pull_request:
    branches: [main]
  push:
    branches: [main]
  workflow_dispatch:

permissions:
  contents: read

jobs:
  complexity:
    uses: lhajoosten/lint-gate/.github/workflows/source-complexity.yml@<reviewed-full-commit-sha>
```

The reusable workflow has read-only repository access, checks out the candidate without persisting credentials, and uses the PR base policy. The first PR that adds the policy can bootstrap it without scanning against a missing base policy. A push or dispatch checks the selected revision. Disable **Source complexity** in Actions to pause this caller.

Use full commit SHAs for the scanner and optional App publisher. The [compatibility channel](docs/compatibility-channel.md) is inactive.

To add an advisory check under your own GitHub App identity, see [GitHub App check setup](docs/github-app-check.md).

To integrate the composite Action directly with an existing job, add it after checkout. Pin it to a reviewed full commit SHA. The analyzer needs no project build. On Linux x86-64 with glibc 2.39 or newer the SHA-pinned Action and reusable workflows try the [verified release image](docs/marketplace-release.md#container-publication) first. They keep the locked Cargo build for unreleased pins and unsupported environments.

```yaml
permissions:
  contents: read

# Steps in an existing job
steps:
  - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
    with:
      fetch-depth: 0
      persist-credentials: false
  - uses: lhajoosten/lint-gate@<reviewed-full-commit-sha>
    id: complexity
```

For pull requests, including forks, the Action scans the checkout with policy from the event's base SHA. Full checkout history makes that commit available locally. Land the policy before enabling the step. A trusted caller can set `policy-ref` to a full commit SHA already present in the checkout, or set `policy-directory` to an absolute directory outside `GITHUB_WORKSPACE` containing the trusted policy files. Keep these inputs under workflow maintainer control. Use `repository` if the checkout is in a subdirectory of `GITHUB_WORKSPACE`.

The Action emits up to ten GitHub annotations and a job summary under **lint-gate quality gate**. Its `report` output is the absolute path to the JSON report on the runner. For private repository sharing, enable access for eligible consumer repositories in Actions settings. [GitHub private Action access](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository#managing-access-for-a-private-repository)

### Compare a pull request locally

Materialize the exact PR base and the candidate checked out in CI. Set `CANDIDATE_SHA` to the PR merge commit when reproducing the reusable workflow.

```bash
git worktree add --detach /path/to/base "$BASE_SHA"
git worktree add --detach /path/to/candidate "$CANDIDATE_SHA"
lint-gate compare --base-root /path/to/base --root /path/to/candidate \
  --base-revision "$BASE_SHA" --candidate-revision "$CANDIDATE_SHA"
```

Comparison uses the policy and baseline from the base directory for both scans. Use `--config` and optionally `--baseline` to reproduce a trusted policy override. The optional revision arguments label the trees you provide. The command scans the full policy-selected workspace, including unchanged code that can be part of a duplicate.

The Actions summary shows new and worsened findings before improvements, fixes, and removals. It counts unchanged findings and displays both locations of each duplicate. The full candidate report remains available through the Action's `report` output. The composite Action labels a clean candidate checkout with its HEAD SHA. A checkout with local changes still uses the working tree for the gate.

### Preview policy changes

Use `policy-preview` to evaluate the same candidate tree with an explicitly trusted policy and baseline and a proposed pair. For example, after preparing proposed files in the candidate tree:

```sh
lint-gate policy-preview --root ./candidate \
  --base-config ./trusted/.lint-action.json \
  --base-baseline ./trusted/.lint-action-baseline.json \
  --proposed-config ./candidate/.lint-action.json \
  --proposed-baseline ./candidate/.lint-action-baseline.json
```

For example, a callable with score 3 and a trusted limit of 3 passes; lowering the proposed limit to 2 reports it as newly blocking, with `base_limit: 3`, `proposed_limit: 2`, `base_outcome: "not_reported"`, and `proposed_outcome: "blocking"`.

The JSON output includes each side's gate outcome and findings, paired changes with both limits and outcomes, and per-rule coverage changes for analyzed files. For example, `waiver_gained` identifies a blocking finding covered by the proposed baseline; `error_to_warn` highlights a severity downgrade. `coverage_dropped` means the proposed policy no longer selects the finding's path or rule; `no_longer_reported` can instead reflect a changed threshold and does not mean source was fixed. Duplication is paired by both exact occurrence ranges. The command only reads files and returns 0 for a complete advisory preview, even if a side blocks. It returns 2 with side-specific diagnostics and no change claims when either evaluation is incomplete, including malformed baselines and empty source selections without `allow_empty`. Both baseline files are required even outside baseline mode.

This preview does not replace the normal PR gate: run `compare` with the trusted base policy and baseline to determine whether the candidate passes.

## Report contract

`scan` writes JSON with `format_version: 2`, `scoring_version`, `mode`, file counts, `findings`, and `diagnostics`. Scored findings include a stable rule ID, severity, score, limit, and disposition (`reported`, `baselined`, or `blocking`). Locations use one-based lines and UTF-8 byte columns, with an exclusive end. Findings are sorted by the first occurrence's path and start position, then by rule. Complexity findings retain the source path, language, callable name, scope, and range. Cognitive findings include the scoring contributions. Use `scan --explain` or `compare --explain` to also group cyclomatic decisions by construct. Each group reports its total points and the first occurrence. The initial point for entering a callable is implicit. PR comments and annotations show up to three leading contributors and a refactoring suggestion. These explanations do not affect scoring. Duplication findings carry two locations in `occurrences`, and `limit` is an inclusive minimum. Diagnostics have distinct types for configuration, baseline, path, source reads, encoding, file size, parser errors, empty scans, and the duplication analysis budget.

`compare` adds a `comparison` object with its own `format_version: 1`, the base and candidate revisions when supplied, and a coverage status. A complete comparison includes an `unchanged` count and an ordered `changes` list. Each change has a category, match status, rule, limit, and previous and current observations when available. Observations include scores, locations, and enforcement disposition. A passing score has a null disposition. A callable crossing the limit is `new`, a callable returning to the limit or below is `fixed`, and a finding without a trusted counterpart is listed as `new` or `removed`. Ambiguous entries are marked and sorted after other entries within their category. Changes between two passing scores are omitted.

Enabling `finally_exit` or `empty_handler` selects report format 3 and comparison format 2. Existing scored findings retain their fields. A `finally-exit` finding carries the statement location, transfer kind and explanation. Its finding and comparison observations omit numeric measurements. Repositories using the GitHub App should upgrade their publisher before enabling the rule in the scanner policy.

When analysis is incomplete, the comparison reports `unavailable` with a reason and any base diagnostics. With an explicit trusted `--config`, you can omit `--base-root` and still receive the full candidate report. The exit code always reflects the candidate gate.

| Exit | Meaning |
| --- | --- |
| 0 | Passed, with possible report-only or baselined findings |
| 1 | Blocking findings |
| 2 | Analysis or invocation failure, including in report-only mode |

See the [cyclomatic scoring contract](docs/rules/cyclomatic-complexity.md), the [cognitive scoring contract](docs/rules/cognitive-complexity.md), and the [Release Log pilot](docs/release-log-pilot.md).

## Rolling Release

Configure `RELEASE_APP_ID` and `ROLLING_RELEASE_BOT` as Actions variables and `ROLLING_RELEASE_PRIVATE_KEY` as an Actions secret. Set `RELEASE_LOG_WRITE_ENABLED=false` to pause release writes. Manual dispatch on `main` without a retry PR runs a read-only preview.

Use a scoped Conventional Commit title and the repository PR template. If an upgrade requires action, put it in a plain `Required action: ...` line in the description. The **Release Log metadata** workflow validates ordinary PR titles and authored commits with read-only access and reruns when the title or description changes.

To verify a release tag and publish the composite Action, see [GitHub Marketplace releases](docs/marketplace-release.md).

## Maintain the rules

Language mappings live in `src/grammar.rs`. An adapter maps a grammar to callable scopes, named containers, and typed cyclomatic decision points. TypeScript cognitive scoring lives in `src/cognitive.rs`. `src/analyzer.rs` owns tree traversal and decision attribution, while `src/model.rs` defines common diagnostics and locations. Keep new rule behavior independent of CLI and Action output. Add a source fixture with hand-calculated scores and assert the observable result through the CLI. Review the rule reference and scoring version when changing the contract.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
```

Use `lint-gate gate` to combine configured source checks and changed-line test coverage into one verdict. The thin workflow accepts an optional `coverage-artifact` from the same run. Standalone source and coverage checks remain available. See [changed-line coverage](docs/changed-line-coverage.md) for the trusted policy, producer contract, CLI, Action, and reproducible fixture.

HTTP error responses and shared adapter behavior can also be validated from consumer-produced test evidence. See [consumer contract checks](docs/contract-checks.md) for their policies, CLI, and reproducible fixture.

## Pull request titles

The quality check requires a scoped title such as `chore(ci): update the workflow pin` or `fix(parser): handle nested calls`. Use a lowercase component. Rolling Release checks each edit and reports the version impact. Add `!` before the colon for a breaking change.
