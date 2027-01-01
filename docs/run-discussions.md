# Run discussions

A result belongs to one provider, repository, PR and authoritative run. Show
the run link, attempt, head, base, tested revision, verdict, issue count,
locations and next action. Include the iteration for Azure Repos. Keep a
successful result visible even after a later failure. Its revision identifies
what passed. Only current required checks decide merge eligibility.

## RC4 feedback setup

1. Pin the [RC4 image](../README.md#stable-and-release-candidate) in the protected comparison workflow. Install the App only on the intended repository. Keep signing credentials on a trusted host outside PR jobs. Verify the repository, workflow, installation, base and head independently before publishing.
2. **GitHub** — Give the App Actions read access for run evidence, pull request write access for comments and checks write access for verdicts. Have a trusted listener observe terminal runs and dispatch a protected default-branch publisher. Verify the App identity and require `Lint Gate (required)` alongside the existing qualification job. A neutral advisory result cannot enforce the gate. The [canary publisher](rc3-canary-publisher-contract.md) accepts a single fixed repository and workflow. Review and bind your own deployment to your IDs and scanner before use.
3. **Source** — Retain `hidden:lint-gate/scan`. Configure a protected visible feedback job and the [Source observer](source-integration.md) with a trusted authenticated session for run and discussion reads. Grant the installation `jobs:read` and `issues:comment` for the App delivery path. Require the verified feedback job and App result after qualification. The hidden scanner cannot post comments.
4. **Azure** — Keep Build Validation required and use the [protected host contract](#protected-host-contract) with a trusted writer. An in-job step alone cannot report cancellation before it starts.
5. Confirm a clean PR passes and a deliberate violation blocks. Check that both results link to their runs and replay updates the same comment. Keep existing required checks in place throughout.

The GitHub and Source canary listeners run on the Galaxy Book. Automatic delivery depends on that laptop staying online with both sessions running. After an interruption, reconnect and reconcile missed runs before relying on feedback. Other installations need their own trusted listener. Installing the image does not provision one.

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

The existing GitHub workflow adapter uses the Rust reconciliation logic directly. It
checks the live open same-repository PR, clean merge revision and trusted
base. It skips stale comparisons and forks. It can comment only when a
report exists. The GitHub App review threads, Source advisory cards, required
checks and scanner report schemas retain their existing behavior.

For a separate default-branch completion observer, use
[githubTarget](../integrations/discussions/github.ts) with `deliver`. Keep
the existing GitHub CLI path for ordinary `pull_request` jobs. These paths
are alternatives. Do not install two writers for the same run.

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

- GitHub.com requires a reviewed `pull_request_target` workflow, a known
  numeric repository and workflow ID, a literal workflow path and a trusted
  default branch. Use the provider's pull number, head SHA and base SHA in
  the run name `lg-pr-<number>-<head>-<base>`. The REST run reports the
  head SHA. The privileged job executes only the reviewed base. Refuse
  forks, unexpected actors and refs before granting write access. Fetch
  the candidate only as data. The gate writes the `Lint Gate / scan`
  check on the head, with external ID `lg:<number>:<run ID>:<head>` and
  summary `Run <run ID> · attempt <attempt> · head <head> · exit <exit>`.
  Use a separate `workflow_run` completion observer with Actions and checks
  read access and PR comment permission. Derive the ticket from that event,
  verify the actor, and bind authenticated fetch to the expected repository.
  The adapter queries the run, comparison and check and reads back the bot
  comment. Missing checks yield incomplete feedback. A verified cancellation
  needs no check. A startup refusal without a usable event cannot be reported
  through this path. More than one page of results fails closed.
  GitHub Actions shares a bot identity across workflows. Use this transport
  only where all writers of checks and bot comments are trusted. Protect the
  workflow definitions and restrict the [event policy](https://docs.github.com/en/rest/actions/policies)
  to the reviewed path and actors. The bot ID alone cannot prove authorship.
- Azure uses the server build, Verify job attempt, PR, iterations and exact
  Build Validation policy. Supply an authenticated fetch implementation bound
  to the personal project and existing Build Service. The adapter sends
  only thread POST and root-comment PATCH writes. It rechecks the result
  and has no branch policy, status or pipeline mutation path. An incomplete
  inventory or an ambiguous write requires a fresh read before retry. For a build
  cancellation observed outside the job, call `azureCancellation(host, pull, build)`
  from the trusted process. It resolves the iteration from the synthetic merge
  commit's two parents and checks the exact repository and Build Validation
  definition. It returns an adapter only when Azure recorded the canceled Verify
  job and its attempt. Use the same serialized `deliver` path. Azure can record
  an attempt even when Verify has no start time. With no native Verify record, leave
  the run unreported.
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
LINT_GATE_BIN="$PWD/target/debug/lint-gate" node --test integrations/discussions/*.test.ts
```

The tests use in-memory provider transports and real CLI subprocesses. They
replay sanitized synthetic scanner outputs for Azure builds 105 through 107
and Source PRs 3 through 5. GitHub and Source reuse the clean fixture.
They neither contact providers nor establish installed permissions.

### Installation boundaries

| Provider | Authoritative event and remaining requirement |
| --- | --- |
| GitHub | Use a reviewed default-branch [pull_request_target](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#pull_request_target) verifier for automatic trusted dispatch. Reject forks and unexpected repositories before granting write access. Fetch the exact head as Git objects only. A default-branch workflow_run observer can check authenticated completion independently of the job. Handle a missing run separately. |
| Azure Repos | Bind the Build Validation ID, source and target, PR iteration and synthetic merge parents. Use the project Build Service in a pinned required template. A retry of the same build keeps its thread. A cancellation before the job runs needs an independent receiver for the [run-state-changed event](https://learn.microsoft.com/en-us/azure/devops/service-hooks/events?view=azure-devops), scoped to the project and pipeline. No such receiver is installed by this integration. |
| TanStack Source | Keep [hidden workflows](https://source.tanstack.com/docs/ci/hidden-workflows) authoritative. They have no write permission. A trusted protected reporter needs an independent run receipt and approved comment access. Check exact head, base, run ID and attempt. A [workflow after trigger](https://source.tanstack.com/docs/ci/reference) inherits the original ref and skips cancellation. A candidate workflow cannot substitute for the reporter. |

Installation of new trusted workflows or event receivers is outside this draft.

### Source completion signals

[App webhooks](https://source.tanstack.com/docs/apps/webhooks) and
[repository webhooks](https://source.tanstack.com/docs/webhooks-reference)
exclude hidden workflow runs. A [Source app](https://source.tanstack.com/docs/apps)
cannot obtain administrator rights. Installing one does not unlock hidden run
details. A protected CI token with permission to comment can read the current PR
checks, but the canary received 403 for run inventory, individual runs and
discussion history. Scheduling that same token cannot supply those reads.

Use an existing authenticated Source CLI session authorized to read the hidden
workflow and the PR discussion. In a separate trusted checkout, set `OWNER`
and `REPO` to the reviewed repository owner and name. Configure the protected
writer on a PR-required branch, pin its commit and restrict its target PR.
Keep credentials in the operator’s existing CLI session. No token export or
cloud credential transfer is required. For example, subscribe to PR check changes with the
[Source CLI](https://source.tanstack.com/docs/cli-watch).

```sh
src watch repo -R "$OWNER/$REPO" --events checks --timeout 90
```

This command only prints events. In the trusted host call `sourceRuns(host, pull)`
at startup, after reconnect, and on checks events for the allowlisted PR. It reads
the bounded native inventory and individual hidden run records. For each returned
adapter, call `deliver(adapter, reporter)` serially using the
[protected host contract](#protected-host-contract). Already recorded results
stay visible when discovery first reencounters a superseded run. A previously
unreported historical run can receive a superseded notice. The observer returns
terminal run IDs without an attempt as unavailable. A failed or truncated inventory
leaves reconciliation for the next successful read.
Filter for the intended PR, bound the wait for completion and reconcile
again on startup to cover missed events. A checks event carries a PR number. It
does not attest a result or identify an attempt. An independent observer must
verify the repository and pull, enumerate the relevant runs, re-read the status,
check live refs and rescan exact Git objects before dispatching a protected
writer. Treat resets, restarts and ambiguous writes as reasons to reconcile.
Never run the observer in PR-controlled code or pass the operator's credentials
to the scanner, the writer or CI. Do not expose hidden logs. Restrict summaries
to authorized readers. Use a single serialized writer with durable ownership
receipts. A create-only writer must stop on replacement requests.

A cancelled run can have status and conclusion `cancelled` while its scan job
has status `completed`. Report cancellation without scanning or granting approval.
If a job never received a verifiable attempt, leave the check unresolved and
surface the missing identity to the operator. Do not manufacture an attempt.
A local observer offers coverage while connected only. It is not an installed
Source service or an unattended delivery guarantee.


### Native canary qualification

RC1 and the now-published RC2 cancellation correction were
exercised on isolated repositories. GitHub produced seven distinct native
results automatically (failed, passed, stale, missing, cancelled, superseded
and policy-tampering cases). Azure's protected Build Validation template
produced four distinct automatic run threads (blocking issue, missing evidence,
stale evidence and passed). Replaying a run retained its original discussion.
Source's connected trusted observer verified six native results and retained
one result per replay, including cancellation with the correction on main.

These are canary results, not installation guarantees for arbitrary repos.
The Source cancellation correction is included in the published RC2 image.
Use the [current verified image digest](../README.md#stable-and-release-candidate) when qualifying that behavior. Keep the provider, verified image, protected workflow and
actual completion signal together when qualifying a consumer. Do not mark a
missing completion event green or grant broader rights to obtain feedback.

### RC3 recovery and RC4 packaging

The native exercises used the [RC3 scanner](https://source.tanstack.com/@lhajoosten/lint-gate/releases/tag/v1.0.0-rc.3) with the reviewed feedback changes. GitHub and Source delivered visible App results. Azure recorded Verify attempts cancelled before execution. Replay retained the original result. The [RC4 release](https://github.com/lhajoosten/lint-gate/releases/tag/v1.0.0-rc.4) packages the scanner from commit `29e247789918cfcebec3f9e0ce20e540455d24ec`. The pulled image reported the expected version and passed clean and blocking fixture checks. The native exercises were not repeated on this image.
