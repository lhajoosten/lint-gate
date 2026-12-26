# ADR 154 — TanStack Source pull request analysis

**Status — proposed, hosted activation blocked.** Snapshot `c13506f1fc795f5e41e90d18441d31237064dd37` is the implementation baseline. Current Source main, live beta documentation, hosted job identity and app attribution have not been independently verified in this snapshot. No pilot, deployment or protection change is recorded here.

## Decision

Keep the native CI scan authoritative. A protected publisher performs a second scan using independently obtained revisions and a fresh trusted Git object store. It accepts no report upload. The provider boundary consists of immutable revision metadata, a committed-tree comparison shared with the existing combined gate, and an advisory feedback writer. GitHub scanning, policy rules and ordinary `compare` exit behavior remain unchanged.

The Source command rejects incomplete comparisons even when the candidate alone would pass. This is deliberately stricter than ordinary `compare`. No branch-name fallback, checkout fallback, candidate policy bootstrap or synthetic green result is allowed.

## Capability matrix and verification sources

The following links identify the contracts to verify before activation. They are reference targets supplied with the issue. This document does not attest to their live contents.

| Capability | Local behavior | Hosted prerequisite or limitation |
| --- | --- | --- |
| [PR metadata and Git revisions](https://source.tanstack.com/docs/rest) | Require exact base, head and merge commit. Verify ordered parents and reproduce the tree with Git. | Confirm immutable repository IDs, open state, visibility, head repository, merge availability and base movement semantics. No merge commit means unavailable. |
| [CI identity](https://source.tanstack.com/docs/apps/ci-identity) | No network listener or job-token acceptance. | Verify workflow discovery, trusted definition selection, PR open and push triggers, required check identity, issuer, JWKS and claims before connecting jobs. |
| [Installation lifecycle](https://source.tanstack.com/docs/apps/build) | Per-binding credential cache, expiry margin, one refresh after 401 and invalidation on denial. | Confirm installation exchange endpoint, authentication, returned repository scope, expiry units, revocation and uninstall behavior. Production minting is blocked. |
| [PR cards](https://source.tanstack.com/docs/apps/pr-cards) | Stable `PUT` suffixes `app-card/sections/lint-gate` and `app-card/status`, with status keyed to head. | Verify API prefix, request bodies, status attribution, limits, stale-head rejection and any conditional-write support. File publication and inline thread creation or resolution are unsupported here. |
| [Webhooks](https://source.tanstack.com/docs/apps/webhooks) | No subscriptions or webhook endpoint. | CI-driven operation avoids introducing an unverified webhook authentication path. |
| Forks and hidden PRs | No privileged candidate execution or report ingestion. | Refuse protected publication for forks, hidden or inaccessible PRs and unknown trust states until independently verified. |
| Architecture | Existing engine and policy semantics apply. | Architecture comparison is unavailable in the scanner. Source exits 2 even if the graph scan succeeds. Keep those consumers on their existing gate. |

## Trusted runner contract

Install Git with `merge-tree --write-tree` support, Node 24 and a reviewed immutable build of the CLI. Build on a trusted host from a reviewed full provider commit using `cargo build --locked --release`. Record `git rev-parse HEAD` and `sha256sum target/release/lint-gate` in protected configuration. Verify the release provenance independently when using a published artifact. A checksum supplied by a PR provides no provenance. Source-native attestation equivalence remains unverified. Keep the executable, checksum, runner and worker outside the candidate and unwritable by jobs.

Create a disposable full-history clone without a candidate checkout, using a fixed approved repository URL and a clean Git configuration. Fetch the exact provider-confirmed revisions. Never import a submitted `.git` directory, hooks, external merge drivers, alternate object stores or repository configuration. Remove fetch credentials before scanning. Git needs a writable object directory to reproduce the merge. Isolate the scanner with OS-level resource limits, no network, no secrets and no access to the publisher filesystem. Run the following in that isolated environment.

```sh
lint-gate source-scan --root "$LINT_GATE_OBJECT_STORE" \
  --base "$LINT_GATE_BASE" --head "$LINT_GATE_HEAD" \
  --candidate "$LINT_GATE_MERGE"
```

The scanner reads regular committed blobs directly. It selects `.lint-gate/policy.json` and the adjacent baseline from the base, with the existing legacy fallback. Install policy on the base first. The consumer [report-only policy](../examples/consumer/.lint-gate/policy.json) is suitable for onboarding. Exit 0 permits the gate, 1 indicates blocking findings and 2 means analysis is incomplete. A missing report, invalid comparison, conflict, unavailable base, unexpected tree or failed executable must fail the job.

The reusable [TypeScript runner](../examples/source/scan.ts) runs with `node examples/source/scan.ts` from a protected provider checkout. Its `LINT_GATE_*` variables are an internal adapter contract, not assumed Source environment variables. Supply `BINARY`, `BINARY_SHA256`, `OBJECT_STORE`, `INSTALLATION_ID`, `REPOSITORY_ID`, `PR`, `BASE`, `HEAD`, `MERGE`, `JOB_ID` and `EVIDENCE_URL` with that prefix from trusted control-plane metadata. The evidence URL must point to the exact Source job. The runner receives no GitHub credentials, app secret, PEM, installation token or user token. Never execute a copy from the candidate.

**Workflow blocker.** The snapshot does not establish the Source TypeScript workflow registration API or a trusted event-to-revision mapping. The runner is an entry point, not an installed Source workflow. Before enabling it, verify the documented workflow location, PR update events, base-controlled job definition, complete history access, cancellation semantics and immutable check identity. If the forge cannot supply a trusted merge, retain the existing required gate. Never substitute a head-only scan.

## App registration and protected publication

1. A human owner `lhajoosten` registers private slug `lint-gate` for selected repositories only. Request `contents:read`, `pulls:read` and `surfaces:write`. Request no extra scopes or webhook events. Install first on a disposable repository and record its immutable installation and repository IDs.
2. Provision the app secret in the protected service secret manager. Restrict outbound access to verified Source endpoints. Never put secrets in workflow variables, artifacts, URLs or logs. Maintain one service binding per approved installation and repository. Remove the binding and discard the worker and token cache immediately on revocation or uninstall.
3. Implement and verify the `ControlPlane` interface in [the publisher](../integrations/source/publisher.ts) against the live API before deployment. `mint` must authenticate the app, restrict the token to the bound repository and scopes, validate the returned binding and convert expiry to Unix milliseconds. `current` must independently fetch the open PR, repo IDs, approved job, current base, head and merge, and return null on ambiguity. Construct the card path and payloads from the verified REST schema. Bound all metadata and token requests by time and response size, reject redirects and redact errors. The interface deliberately has no default live implementation.
4. A future HTTPS service may expose `POST /v1/source/jobs` on a maintainer-controlled domain only after verifying the Source job identity contract. Pin the issuer and JWKS endpoint, allow only the documented asymmetric algorithm, validate the signature, key ID, issuer, audience, app slug, expiry, issued-at and not-before. Require trusted job status, exact repository and head repository IDs, PR number, ref, SHA, allowed workflow revision, run and job IDs. Bind these to independently fetched metadata. Atomically claim each issuer and token ID until expiry in durable storage and reject replay before any write. Reject unsigned or expired identities, untrusted forks and submitted reports. This endpoint and verifier are not implemented. Do not expose the publisher directly to candidate jobs.
5. Independently fetch a new object store for the verified binding and invoke the worker with protected scanner settings. In production isolate the scanner process from the credential holder using a separate sandbox, including filesystem and process isolation. Environment filtering alone is insufficient. Serialize publication per PR across all service replicas. The current in-process queue covers one publisher instance only. Recheck the PR before every write and retry. A push after the final read can race a section mutation unless the server offers conditional writes. Verify this limitation in the pilot before enabling feedback.

The worker writes pending, rescans, replaces one section and writes success only after complete passing evidence. A failed scan produces failure and an unavailable message. A delivery error is logged separately and cannot change the native scan verdict. Inspect structured installation, repository, PR, head, job and outcome logs. A 401 permits one refresh, 403 or 404 stops, and network failures, 429 and server errors have bounded retries. Investigate stale associations before rerunning. Rotate the secret in protected storage, restart workers to evict cached tokens and revoke the previous credential after verification.

## Verification and rollout record

Run from the reviewed checkout and attach actual output to the draft PR.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
node --test integrations/source/feedback.test.ts
```

These commands have not been executed in this snapshot. Record the provider and consumer commits, artifact digest, Git and Node versions, PR URL, base/head/merge IDs, job and check URLs, app actor and section identity for every rehearsal. Compare the same clean, violating, baseline and advisory fixtures against the GitHub path. Exercise policy edits, invalid evidence, forged merges, stale and closed PRs, replay, revoked grants, separate tenants, retries and hostile paths. Verify no stale green status after a push and no duplicate section on rerun.

Start in report-only mode. After reviewing results, switch the trusted base policy to strict in the disposable repository. Demonstrate that the observed native job blocks a violation, passes its fix and fails incomplete analysis. Require only that native check after an authorized protection change. Keep the app advisory. Hosted identity, wire compatibility, replay protection, isolation and parity remain release blockers until evidenced. To roll back, disable publication, restore the previous protected scanner pin and gate, revoke installation access, uninstall the app and destroy credentials. Do not remove existing protection before an equivalent gate is verified.
