# RC3 canary publisher dispatch contract

The central publisher workflow accepts the repository dispatch event
`lint-gate-rc3-qualification-completed` on its default branch.

The dispatch payload is limited to these fields:

```json
{
  "repository_id": 1520723089,
  "pull_request": 17,
  "head_sha": "0123456789abcdef0123456789abcdef01234567",
  "source_run": 53172527840
}
```

The values identify one completed `pull_request_target` run from the fixed public
canary repository. The publisher independently reads the current PR and native
Actions run. It rejects a different repository ID, workflow, event, run, attempt,
PR base, or head. It never takes an image, script, scanner output, or credential
from the dispatch payload.

If GitHub omits the PR/head association from the native Actions run record, the
publisher may use only the `lint-gate-pr-provenance` artifact attached to that
exact source run and attempt. The artifact must match schema 1, repository ID,
PR number, head SHA, base SHA, run ID, and attempt. The artifact is produced by
the trusted base workflow after it verifies the event and current PR. Missing,
expired, ambiguous, or contradictory provenance fails closed.

Run `python3 scripts/watch-rc3-canary.py` once from a trusted local checkout with
the existing authenticated GitHub CLI. The foreground process polls the latest
100 qualification runs every 20 seconds. It accepts terminal runs from the
verified owner on the fixed repository, workflow and same-repository PR head.
The script checks the App's per-run comment marker before dispatching. The
publisher independently validates each event and holds the App key on GitHub.
The canary checkout receives no App key or write token. Keep the operator
computer online. Stopping this process pauses automatic dispatch. Restart it
to reconcile recent current heads. There is no timer or installed service.

The publisher writes per-run informational feedback as `Lint Gate (advisory)`.
The separate `Lint Gate (required)` context is successful only for a verified
RC3 scan pass on the exact current PR head. Findings, cancellation, failure,
incomplete evidence, and stale source runs cannot produce a successful required
verdict. A stale run leaves the newer head-bound required result unchanged.

Only the public repository with ID 1520723089 and workflow ID 476885548 is eligible.
PR 2 introduces the first Rust source and policy. Its exact audited head and base
require a full standalone scan of one Rust file under the publisher's independently
pinned strict limit of 1, with no diagnostics or findings. Its comment labels that
initial result separately. Every later PR requires a complete base comparison.
