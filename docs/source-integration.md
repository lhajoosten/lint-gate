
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

Configure minimum job trust as `trusted` and list only the approved HTTPS service host. Use [the notifier template](../examples/source/notify.ts) with that host after verifying the service. Keep the app secret in the protected service. No webhook subscriptions or setup-code handler are needed when the owner records the installation ID out of band.

The service components are [the REST control plane](../integrations/source/api.ts), [the job verifier and request handler](../integrations/source/jobs.ts) and [the publisher](../integrations/source/publisher.ts). The handler rejects a body, validates the signed identity and claims each token ID in a durable SQLite replay log. Run a single protected publisher instance with a protected writable replay-log directory, one binding per installation/repository, and network restricted to the approved ingress and documented Source endpoints. SQLite solves replay across restarts of that instance. Distributed queueing and publication ordering need separate validation before scaling.

[The loopback service](../integrations/source/service.ts) wires that handler to the independent Source REST reader and Docker scanner. It checks the live repository, open PR, and running job record against the signed identity. It pins the notifier's exact bytes at both the trusted base and head, builds an object store from a protected bare mirror, and validates the independently scanned report before submitting it to the existing freshness-checked publisher. A missing or changed workflow, unreadable run, mismatched revision, reused job or invalid report prevents writes.

Run `node integrations/source/service.ts /protected/config.json` from the reviewed provider directory on Node 24 or newer. Supply credentials through stdin as one JSON object with `appSecret` and `reader` from the protected secret store. The file contains configuration only:

- `scope` has `installation`, `repository`, `fullName`, `baseBranch`, `appId`, `workflow`, and `job`. Use workflow `lint-gate-feedback` and job `notify`.
- `allowed` repeats the independently approved installation ID, repository ID and full name. Keep `publishAdvisory` false until the hosted trial is approved.
- `worker` has absolute paths `mirror` and `scanner`, their approved scanner checksum `scannerSha256`, the local immutable Docker image ID `imageId`, and `workflowSha256` for the reviewed notifier installed as `.source/workflows/lint-gate-feedback.ts`. Use an image containing Git and GNU timeout. The protected operator refreshes the bare mirror from the fixed Source repository outside the service. Both exact objects must be present. The scanner container has no network or credential inputs and only receives the copied binary and a temporary object store.
- Set `replayPath` to a protected absolute SQLite path and `port` to a free loopback port.

Source documents `GET .../ci/runs/<run>` with `jobs:read`. Neither app grant set includes it. Use an independently authorized read-only credential for the service's `reader`, scoped to the pilot. Source must reach the loopback listener through an approved HTTPS receiver forwarding only `POST /v1/source/jobs`. Set the exact receiver host in Source's job token host configuration and in the reviewed notifier's egress. The service has no external listener. Complete a real signed request and card round trip before claiming live publication. [Source CI REST reference](https://source.tanstack.com/docs/ci/reference#rest-and-mcp) · [Source CI identity](https://source.tanstack.com/docs/apps/ci-identity)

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

The [Rust example](../examples/source/strict-rust.ts) is an administrator-owned hidden workflow for a base policy covering `src/**/*.rs`. Adapt the control paths to each repository and language. The scanner is built from an immutable provider revision away from the candidate checkout. It reads the exact base and head from Source. The check rejects an empty scan, a non-strict base, missing comparison evidence, parser diagnostics and any error. Warnings alone are non-blocking.

Before requiring `hidden:lint-gate/scan`, verify clean, violating, warning and unavailable controls and inspect the hosted result for the current PR head. The controls create temporary Git histories on the runner. They do not execute project code or modify the actual checkout. Preserve existing branch protections, require current heads and refuse skipped checks. Enable architecture checks only when both committed graphs resolve on the runner.


## Architecture comparisons in Source

Provide the pinned dependency-cruiser 17.3.8 executable outside the project via `LINT_GATE_DEPCRUISE`. Both invocations use the architecture rules from the base commit. The scanner reads two independent trees reconstructed directly from Git blobs. It never installs packages or borrows dependencies from the working copy. A repository requiring packages absent from these trees still needs isolated, verified dependency materialization before enabling this check.

On success, comparison format 3 adds `comparison.architecture`. Its `added` and `removed` arrays describe violations by rule, source, target, ordered cycle and effective severity. Its `unchanged` count includes retained duplicates. A changed edge appears as one removal and one addition. The ordinary findings list still contains every candidate violation. Strict mode blocks retained errors as well as new errors. Warnings remain visible. An incomplete comparison has no architecture delta.

For protected pnpm projects, see [frozen dependency resolution](source-frozen-resolver.md).
