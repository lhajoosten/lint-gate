# Run discussions

A result belongs to one provider, repository, PR and authoritative run. Show
the run link, attempt, head, base, tested revision, verdict, issue count,
locations and next action. Include the iteration for Azure Repos. Keep a
successful result visible even after a later failure. Its revision identifies
what passed. Only current required checks decide merge eligibility.

## Delivery

1. Verify the provider event and query the live comparison. Verify the run,
   workflow identity and immutable scanner independently of PR-authored inputs.
   Never execute candidate scripts or deserialize candidate-supplied verdicts
   in a writer. Never copy secrets, hidden logs or private job artifacts into a PR.
2. Match only the expected bot's comments on this PR. The first line identifies
   the provider, run, head, base, tested revision and attempt. An Azure adapter
   must also bind the iteration. A marker alone proves nothing.
3. Create once for a new run. Reconcile a newer attempt against the same
   record. Ignore an identical delivery or older attempt. Reject a conflicting
   revision or multiple matches. Leave historical and human comments intact.
4. Serialize writers for a PR. After an ambiguous write, read back the full
   inventory before retrying. A list followed by a create cannot enforce
   exactly-once delivery across concurrent writers.
5. Keep scan exits independent of delivery. Report 0 as passed, 1 as blocked
   and 2 as incomplete. A trusted observer may report a cancelled or superseded
   run without issuing approval. Without an authenticated terminal event,
   leave the check pending or failed and never infer success from silence.

## Supported paths

The GitHub workflow adapter uses the Rust reconciliation logic directly. It
checks the live open same-repository PR, clean merge revision and trusted
base. It skips stale comparisons and forks. It can comment only when a
report exists. The GitHub App review threads, Source advisory cards, required
checks and scanner report schemas retain their existing behavior.

The [Azure](../integrations/discussions/azure.ts) and
[Source](../integrations/discussions/source.ts) adapters call the same
Rust logic through `lint-gate discussion-plan`. The command reads one
trusted JSON request from stdin, bounds input at 8 MiB and returns a create,
replace or unchanged decision. Invalid input or a conflict exits 2. Its
exit code concerns the delivery plan only. It has no credentials, network
client or authority to set a status. Never apply its output to a PR outside
the verified scope.

### Protected host contract

Use [deliver](../integrations/discussions/report.ts) from a serialized
trusted process outside the checkout. Supply an absolute, verified binary
path and a scan callback. Resolve the ticket from a trusted provider event.
The callback must run the pinned verifier against independent Git objects,
verify the exact comparison including merge parents and tree where applicable,
and return the observed process exit, verified run identity and report.
The report projection uses `base`, `head`, `scan` (source exit), `exit` (gate
exit), `gate` and `findings`. See the [sanitized fixtures](../integrations/discussions/scans.json).
This adapter supports the strict source and changed-line coverage profile.
The host must check its trusted policy, tool identity and evidence origin
before returning. A matching revision in a candidate artifact is insufficient.
Missing, contradictory or mismatched evidence yields incomplete feedback.

- Azure uses the server build, Verify job attempt, PR, iterations and exact
  Build Validation policy. Supply an authenticated fetch implementation bound
  to the personal project and existing Build Service. The adapter sends
  only thread POST and root-comment PATCH writes. It rechecks the result
  and has no branch policy, status or pipeline mutation path. An incomplete
  inventory or an ambiguous write requires a fresh read before retry.
- Source verifies the hidden run and scan attempt, latest run, protected
  rule, same-repository open PR and both live Git refs. Its host supplies
  scoped reads, live refs, a durable ownership check and a PR-only publication
  capability. A shared bot name alone cannot prove ownership. Only publish
  an independently rescanned, disclosure-safe summary. A run link may require
  admin access. Refuse a truncated timeline. The existing card token has no
  discussion grant. No comment writer or new grant is installed by this code.
- Never treat a terminal event missing its authenticated job identity as a
  successful scan. An unavailable job or terminal observer leaves a gap in
  feedback. Report cancellation only when the provider confirms it. A
  superseded result must never update the required check.

### Local verification

With Node 26 and the locked Rust build, run the offline adapter suite from
the repository root.

```sh
cargo build --locked
LINT_GATE_BIN="$PWD/target/debug/lint-gate" node --test integrations/discussions/report.test.ts
```

The tests use in-memory provider transports and real CLI subprocesses. They
replay sanitized synthetic scanner outputs for Azure builds 105 through 107
and Source PRs 3 through 5. The Source pass case reuses a clean fixture.
They neither contact providers nor establish installed permissions.

### Installation boundaries

| Provider | Authoritative event and remaining requirement |
| --- | --- |
| GitHub | Use a reviewed default-branch [pull_request_target](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#pull_request_target) verifier for automatic trusted dispatch. Reject forks and unexpected repositories before granting write access. Fetch the exact head as Git objects only. A default-branch workflow_run observer can check authenticated completion independently of the job. Handle a missing run separately. |
| Azure Repos | Bind the Build Validation ID, source and target, PR iteration and synthetic merge parents. Use the project Build Service in a pinned required template. A retry of the same build keeps its thread. A cancellation before the job runs requires a separate authenticated build-completion observer. |
| TanStack Source | Keep [hidden workflows](https://source.tanstack.com/docs/ci/hidden-workflows) authoritative. They have no write permission. A trusted protected reporter needs an independent run receipt and approved comment access. Check exact head, base, run ID and attempt. A [workflow after trigger](https://source.tanstack.com/docs/ci/reference) inherits the original ref and skips cancellation. A candidate workflow cannot substitute for the reporter. |

Installation of new trusted workflows or event receivers is outside this draft.
