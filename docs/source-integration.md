
# ADR 154 — Native TanStack Source Lint Gate

**Status — draft for a disposable pilot.** Source main was verified at `c13506f1fc795f5e41e90d18441d31237064dd37`. The native scan, example workflows and advisory publication boundaries have local verification. Hosted activation requires the owner and the Source checks listed below.

## Decision

Use the existing Rust scanner and committed-tree comparison. Source CI supplies the exact run base and head. Lint Gate reproduces a clean three-way merge using Git, then compares it against the policy and baseline committed at the run base. With no provider candidate commit, Lint Gate records the computed tree as a deterministic, local comparison commit. If a candidate commit is supplied, Lint Gate requires its ordered parents and tree to match. A conflicting merge, shallow object store, unavailable policy input, unsupported comparison or scanner failure cannot pass.

Use an admin-managed hidden workflow for the authoritative check. An ordinary PR can edit a workflow stored in its branch. The separate notification workflow requests advisory app feedback and carries no app secret or install token. The protected service accepts identity only and independently rescans committed inputs. Keep the GitHub gate on its existing policy and evidence contracts.

## Source capability matrix

| Capability | Documented contract and rollout decision |
| --- | --- |
| [PR metadata](https://source.tanstack.com/docs/rest#read-a-pull-request-without-loading-its-diff) and [CI revisions](https://source.tanstack.com/docs/ci/reference#ctx) | REST provides base and head, and its merge commit is populated after merge. CI supplies the base branch commit at run start and the head under test. Compute the merge tree locally. A forge-supplied pre-merge merge commit and exact hosted merge-tree parity are unverified. |
| [Native CI](https://source.tanstack.com/docs/ci/reference#triggers) and [hidden workflows](https://source.tanstack.com/docs/ci/hidden-workflows) | PR open, reopen and synchronize are documented triggers, with cancellation when appropriate. Hidden workflows are admin-managed. The default template has no job egress or write permissions, and a hidden workflow can supply `hidden:lint-gate/scan` as a required check. Verify full-history checkout, digest-pinned image support in a hidden job, and check freshness when the base moves in the pilot. |
| [Job identity](https://source.tanstack.com/docs/apps/ci-identity) | Source injects an RS256 identity in a request header sent only to configured hosts. The base workflow must name the app. A hidden job receives no app identity. Claims include immutable repo and app IDs, PR, run, job, workflow, ref, SHA, trust and fork status. The token carries no workflow-definition commit. Independently validate the job, current comparison and configured trusted execution boundary before publication. |
| [Installations](https://source.tanstack.com/docs/apps/build#the-routes-of-the-app-server) and [scopes](https://source.tanstack.com/docs/apps) | Exchange the protected app secret for an installation token. The client requires a picked install for exactly the configured repository and the exact grant set for the selected mode. The default requires the three minimal grants. No repo scope is assumed from a bearer token. Cached credentials refresh before expiry and are discarded on denial. Live expiry encoding, installation exchange and revocation behavior require pilot evidence. |
| [Card, status and files](https://source.tanstack.com/docs/apps/pr-cards) | `PUT` replaces one section at a stable key. The status has its own head SHA and cannot meet a required check after the PR changes head. Sections have no documented expected-head or expected-base precondition. A push can race the final read and a section write. Keep cards advisory, label the revisions in the card, and keep app status out of branch rules. App card writes after close are refused. Reopening does not reopen the app card. |
| [Forks](https://source.tanstack.com/docs/ci/forks) and hidden PRs | The native job runs without app credentials, subject to Source approval and object availability. Privileged feedback declines fork, untrusted, hidden or inaccessible PRs and mismatched or unavailable metadata. Its initial scope is open public PRs from the same repository. |
| [Webhooks](https://source.tanstack.com/docs/apps/webhooks) and review threads | There is no webhook receiver or event subscription in this design. The app-card API documents an optional file surface. This implementation uses only a section and commit status. Equivalent app-authored inline review and resolution are unverified. |
| Architecture and provenance | For architecture policies, Source checks the exact base and computed merge with the same trusted rules. Missing engines and unresolved imports on either side exit 2. A Source-native equivalent to the GitHub artifact attestation and hosted comparison provenance remains unverified. |

## Native workflow pilot

1. Build the scanner from the reviewed full provider commit with `cargo build --locked --release`. Record the commit and the executable SHA-256. Build a reviewed Linux CI image with Git 2.43 or later and the scanner at `/usr/local/bin/lint-gate`. Run as nonroot. Pin the immutable image digest and record the Git version. Verify provenance and the scanner checksum outside any PR. The placeholder image in the example deliberately cannot be pulled.
2. Install the [consumer report-only policy](../examples/consumer/.lint-gate/policy.json) on the base in a disposable repo. If using a baseline, commit the adjacent baseline on the base as well. In a protected copy of [the native workflow template](../examples/source/native-check.ts), set the reviewed image digest and intended base branch. The owner installs it as the `lint-gate` hidden workflow following the Source guide. The job must have full base and head history. A missing object fails the job.
3. Rehearse a clean PR, a new violation, a policy edit, a missing comparison and a new head after a passing job. Record the PR, revisions, artifact digest and native check and run links. Switch the pilot base to strict only after reviewing report-only results. When the owner authorizes enforcement, require `hidden:lint-gate/scan`, select **Require the branch to be up to date**, and leave **Count skipped checks as passed** off. Keep the app advisory. [Source branch rules](https://source.tanstack.com/docs/ci/branch-rules#require-an-up-to-date-branch)
4. In the approved hosted pilot, start with a fixture PR whose required check is green. Advance only the base with a stricter lint rule that the base code passes and the candidate violates. Verify the unchanged, previously green PR head cannot merge. Update the PR head with the new base and verify a new hosted run blocks the intended violation. Record the exact old and new base and head commits and the actual hosted run and check URLs for both outcomes.

For the disposable pilot, [the pinned build draft](../examples/source/pilot-native-build.ts) can avoid publishing a scanner image. It selects a reviewed Rust image by digest and checks out the public provider at a full commit before the locked build. The workflow passes only Git objects to the compiled scanner and strips the job environment. A hosted review must confirm that the hidden workflow can fetch the pinned extra checkout and crates dependencies, and must capture the run and check URLs before applying the required rule. This draft targets only `pilot/lint-gate-base`.

The local Source CLI chooses the checked-out commit and its parent. With the template copied to a temporary repository under `.source/workflows/`, run:

```sh
src ci plan --json
LINT_GATE_LOCAL_BINARY=/absolute/path/to/reviewed/lint-gate \
  src ci run lint-gate scan --no-forge-cache
```

Local mode does not pull the pinned image or reproduce hosted trust. For divergent base/head testing, run the scanner directly in a clean, full-history object store:

```sh
lint-gate source-scan --root "$LINT_GATE_OBJECT_STORE" \
  --base "$LINT_GATE_BASE" --head "$LINT_GATE_HEAD"
```

Use a fresh Git object store acquired from the fixed approved repository with a clean Git configuration. Exclude candidate hooks, alternates, replacement objects, custom drivers, credentials and executable code. Isolate the scanner with OS-level resource limits, no network, no secrets and no access to the publisher filesystem. Exit 0 means policy passed, 1 means policy blocked and 2 means unavailable.

## Advisory app handoff

The owner `lhajoosten` uses the existing private `lint-gate` app and starts with one approved disposable repository. The default transport accepts only `contents:read`, `pulls:read` and `surfaces:write`. The existing five-grant app adds `contents:write` and `pulls:create`. Source documents the token exchange with the installation's granted actions and lists no request fields for downscoping. [Source app token exchange](https://source.tanstack.com/docs/apps/build#the-routes-of-the-app-server)

For the five-grant app, pass `{ allowed: { installation, repository, fullName }, publishAdvisory: false }` as the fifth `SourceControl` constructor argument. Populate the allowlist from protected owner-approved configuration using the exact installation ID, repository ID and `owner/name`. Set `publishAdvisory: true` only for the approved hosted trial after the evidence provider and isolated worker are ready. The transport keeps this write-capable token in memory, checks the exact grants and picked repository set on each exchange, and permits only the current PR's Lint Gate section and head status writes. The allowlist constrains this service's requests. The Source credential retains its five grants.

By default each exchange must cover just the configured target. For a shared picked installation, independently reconcile the owner installation list with the selected repository IDs first. The protected service settings can include an explicit `pickedRepositories` array of every approved same-owner `owner/name`, including the target. An extra, missing, duplicate or foreign repository stops the exchange. This list describes the credential only. Keep one service binding per target and keep advisory delivery disabled until verified. After changing the selection, restart the service with the reviewed list to discard cached tokens. Never populate the list from a job or token response.

### Source canary using the operator's local CLI

From the trusted observer checkout, put the authenticated Source CLI on PATH and run
`node integrations/source/watch-canary.ts RUN_ID ABSOLUTE_GIT_DIR ABSOLUTE_SCANNER_PATH`.
Use a local Git object store containing both current commits and the verified RC3 binary
extracted from the pinned image, with the image cached in Docker. The worker checks
the binary and workflow hashes. It does not run code from the pull request.

For automatic delivery, replace RUN_ID with `--follow`. Start one foreground process
from the trusted observer checkout and keep the operator host online. The existing
Source CLI subscribes to repository run events. Each event wakes a fresh read of
the pinned workflow. At startup and on reconnect, the observer checks the newest
run for each approved branch among the latest 100 workflow runs. Existing matching
App comments and statuses are left alone. The CLI refreshes only authenticated
Git objects for a passing scan. Stop with Ctrl+C. There is no auto-start on reboot.
Use `node integrations/source/watch-canary.ts --audit` for a read-only listing.
Supplying a single RUN_ID watches only that run and exits after processing it.
The operator's existing Source CLI reads the latest run and PR timeline for duplicate
detection. The App grant lacks issues:read. The App authenticates from Secret Service
and reads native CI, PR, check and Git evidence before publishing under its own identity.
The operator's CLI never posts feedback. Run one observer at a time for a given PR.
For a replay use the same run ID. An outdated run is refused before publication.

### Optional signed webhook transport

The local poller is implemented in integrations/source/service.ts. It reads completed ci_run events from the shared Neon inbox over outbound connections, validates current repository, PR, run and notify-job attempt evidence, rescans with the pinned Docker scanner, and writes the idempotent comment and current-head status before acknowledging the row. It does not open an HTTP listener.
Run node integrations/source/service.ts /protected/source-canary.json on Node 24 or newer with SOURCE_APP_SECRET and DATABASE_URL in the local protected environment. The config file contains no credentials:

- scope has installation, repository, fullName, baseBranch, appId, workflow and job. Use workflow lint-gate-feedback and job notify.
- allowed repeats only the approved installation ID, repository ID and full name; keep publishAdvisory true only for this authorized canary.
- worker has absolute mirror and scanner paths, scannerSha256, immutable Docker imageId, and workflowSha256 for the reviewed notifier. The service refreshes the protected bare mirror outside the worker; the scanner container has no network or credential inputs.

The Vercel ingress has SOURCE_APP_ID, SOURCE_WEBHOOK_SECRET and DATABASE_URL. Configure the existing lint-gate Source app to send only ci_run events to the Vercel route. Its actual registered app ID is distinct from install ID 2ae85415-007b-4e0b-9842-fa38c6055f4a; obtain the exact value from Source app settings. No inbound connection to the local poller is required. The app uses its approved jobs:read grant for run/job evidence; it does not use an independent REST reader credential.

Before each card mutation and retry, the publisher checks open PR metadata and independently reads the configured base and signed same-repository head branch over authenticated Git HTTPS. Stored PR commit IDs alone cannot authorize a write. Missing, unreadable, or moved refs suppress mutation. Verify installation-token Git access in the hosted pilot. [Source Git remotes](https://source.tanstack.com/docs/switch-from-github) · [Git ref lookup](https://git-scm.com/docs/git-ls-remote)

A scanner exception or malformed result produces a redacted unavailable section and current-head failure after freshness is rechecked. A scoped install token refreshes once on 401, and 403 or 404 stops the write. Transient errors have bounded retries. The app uses one stable section and a head-specific status. Scanner results and delivery outcomes are logged separately with installation, repository, PR, head and run ID. A delivery failure has no effect on the native CI result. Never log response bodies, bearer tokens or scanner diagnostics at the service boundary.

To rotate the app credential, provision the new secret in the protected host, restart to evict the cache, verify the approved pilot and revoke the old secret. To roll back, disable the notifier and service, uninstall the pilot app, remove the binding and dispose of the token cache. Keep the existing required gate until its replacement has current-head pass, fail and unavailable evidence.

## Verification

Run the repository checks on the reviewed commit:

```sh
npm --prefix architecture-engine ci --ignore-scripts --no-audit --no-fund
export LINT_GATE_TEST_DEPCRUISE="$PWD/architecture-engine/node_modules/.bin/depcruise"
cargo +1.88.0 fmt --check
cargo +1.88.0 clippy --locked --all-targets -- -D warnings
cargo +1.88.0 test --locked --release
node --test integrations/source/*.test.ts
```

The draft PR records the actual results and commit. Hosted app attribution, merge enforcement, fork/hidden behavior, provider merge parity and the installation and status round-trip remain pilot evidence requirements.

## Strict native enforcement

## Visible Lint Gate canary controller

The local controller implementation is in `integrations/source/service.ts`, with the HMAC receiver and durable inbox in `integrations/source/webhooks.ts`, the completion checks in `integrations/source/completion.ts`, and the Source app token, status and comment adapter in `integrations/source/api.ts`. This section supersedes the draft advisory-only handoff above for the named canary.

The Vercel HTTPS receiver route is POST /v1/source/webhooks. Configure the existing lint-gate Source app to send the ci_run event there. Set SOURCE_APP_ID to the app's registered ID from Source app metadata; installation 2ae85415-007b-4e0b-9842-fa38c6055f4a is not the app ID. The route accepts only signed events for that installation and repository lhajoosten/lint-gate-canary-1942a5b (repository ID 45a6afda-de1b-4377-8f25-fc660d5663d3). It verifies the raw-body HMAC and Source app/install headers before durably queuing a normalized terminal event in the shared Neon Postgres inbox. It acknowledges after the insert. Started events are acknowledged without writes.

The visible job leaves the app status pending. After `completed`, the controller rereads the run and pull request using the existing app token, checks the configured workflow, trusted run, exact PR/base/head, and reads the current `notify` job attempt from the run's `jobs` array. It rescans only a successful current attempt using the pinned isolated scanner. A completed cancellation or run with no started job gets one app-authored per-run comment marked `attempt not started` and a failure status. The comment is upserted by a stable keyed marker; status writes remain head-bound. A stale or unreadable run cannot pass.

The service's pilot binding is hard-limited in code to the exact canary installation, repository ID and full name. The approved app install is account-wide, so a minted token reports `repos: all`; the service allows that response only for this exact visible-check binding and its REST path helper rejects every other repository. It requires exactly the seven existing actions: `contents:read`, `contents:write`, `pulls:read`, `pulls:create`, `surfaces:write`, `jobs:read`, and `issues:comment`.

The local Node worker requires Node 24 or newer, Git, Docker with the already pulled approved scanner image, the shared Neon database, and SOURCE_APP_SECRET in its protected local environment. It polls the inbox over outbound connections only, rereads current PR/run/job evidence, rescans, publishes the idempotent comment and head status, then records the terminal run key and deletes the queued payload. A stopped worker resumes queued events after restart; an expired 180-second lease is recoverable. No Source App secret is present in Vercel.

The only public endpoint needed for this canary is the owner-selected Vercel webhook URL. The local worker has no listener and needs no public worker hostname, tunnel, inbound port or scheduler. Keep the existing hidden gate and branch protections until visible current-head, blocked, unavailable, retry-attempt and pre-start-cancellation scenarios pass. The app ID and webhook endpoint/event still require owner configuration.

The [Rust example](../examples/source/strict-rust.ts) is an administrator-owned hidden workflow for a base policy covering `src/**/*.rs`. Adapt the control paths to each repository and language. The scanner is built from an immutable provider revision away from the candidate checkout. It reads the exact base and head from Source. The check rejects an empty scan, a non-strict base, missing comparison evidence, parser diagnostics and any error. Warnings alone are non-blocking.

Before requiring `hidden:lint-gate/scan`, verify clean, violating, warning and unavailable controls and inspect the hosted result for the current PR head. The controls create temporary Git histories on the runner. They do not execute project code or modify the actual checkout. Preserve existing branch protections, require current heads and refuse skipped checks. Enable architecture checks only when both committed graphs resolve on the runner.


## Architecture comparisons in Source

Provide the pinned dependency-cruiser 17.3.8 executable outside the project via `LINT_GATE_DEPCRUISE`. Both invocations use the architecture rules from the base commit. The scanner reads two independent trees reconstructed directly from Git blobs. It never installs packages or borrows dependencies from the working copy. A repository requiring packages absent from these trees still needs isolated, verified dependency materialization before enabling this check.

On success, comparison format 3 adds `comparison.architecture`. Its `added` and `removed` arrays describe violations by rule, source, target, ordered cycle and effective severity. Its `unchanged` count includes retained duplicates. A changed edge appears as one removal and one addition. The ordinary findings list still contains every candidate violation. Strict mode blocks retained errors as well as new errors. Warnings remain visible. An incomplete comparison has no architecture delta.

For protected pnpm projects, see [frozen dependency resolution](source-frozen-resolver.md).

### Visible App check for enrolled release repositories

The canary continues to use its protected completion observer. Rolling Release and
Upkeep use a separate entry point that reads the open PR and fetches its exact
base and head from Source. It runs the published RC4 scanner in a disposable,
network-disabled container. A failed PR workflow does not supply a verdict or
execute code on the controller. The scanner loads policy from the base commit.

The controller requires a public, same-repository PR into main, with main as the
sole parent of the proposed commit. Source records App status against the head.
This constraint and the required linear, up-to-date PR rules prevent success
from applying to a PR after main advances. Other comparisons remain blocked.
The initial rollout covers one-commit PRs. Rebase or squash updates onto current
main before retrying.

Run from the reviewed Lint Gate checkout on the trusted WSL host. Use the
existing unlocked Lint Gate App credential in Secret Service. Preload the RC4
image by the digest in the README. For Rolling Release, set
`LINT_GATE_RR_RUNTIME` to the protected resolver root with `node/node`,
`engine/node_modules`, `reviewed` and `reviewed.json`. Provision it using the
[reviewed dependency procedure](source-frozen-resolver.md). Never use the PR
checkout as the runtime root. Upkeep uses the scanner without that runtime.

```sh
node integrations/source/watch-pulls.ts lhajoosten/rolling-release 350 --preview
node integrations/source/watch-pulls.ts lhajoosten/rolling-release 350 --publish
node integrations/source/watch-pulls.ts lhajoosten/upkeep-bot - --follow
```

Run at most one publisher per repository. Stop its polling session before
running a one-off publication for that repository. The controller waits for
App status and comment readback on the exact comparison and reuses the
comparison's comment on replay. Keep the host and unlocked session online.
When the host or evidence is unavailable, new heads lack a passing App check.

Keep existing hidden checks required during qualification. Verify the actual
`app:lint-gate` verdict and `lint-gate[app]` comment on each repository, including
a blocked comparison, before changing required checks. Add the real App check
to branch protection before removing a hidden check. Keep the existing
up-to-date and linear-history rules and all other branch protections.
