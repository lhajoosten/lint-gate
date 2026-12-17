# Lint Gate compatibility channel

**Inactive.** [The proposed rollout](https://github.com/lhajoosten/lint-gate/issues/47) was superseded by explicit release pins. Use the [pinned consumer template](../examples/consumer) for signed container scans. The following notes describe the unactivated design.

`consumer-v1` was proposed as an opt-in provider branch for compatible updates. Pin a full provider commit in both reusable callers to select an immutable runtime. Both callers and the App publisher still execute the actual commit recorded by GitHub Actions for their workflow invocation. The scanner records its provider, base and candidate commits in its job summary. The App publisher records the scanner commit and verified source run it used. Retain the run URLs, summaries and evidence file for replay.

## Compatibility contract

While `consumer-v1` is supported, a successful compatible update preserves the interpretation of existing policy and baseline files, the gate outcome for the same source and policy, and the App's versioned evidence, check identity and disposition. It may add rules that are inactive unless selected explicitly. A change that cannot maintain this behavior requires a separately named compatibility channel and migration guidance. Provider maintainers own channel protection, promotion and rollback.

The compatibility workflow is disabled until a provider maintainer creates both protected `consumer-v1` and `consumer-rehearsal-v1` branches. Restrict changes to those refs to the channel promotion App and designated administrators. The scanner and publisher accept `refs/heads/consumer-v1` for the publisher's `scanner-workflow` input. Use `consumer-v1` after the `@` in GitHub Actions `uses` fields. The built-in publisher verifies the branch name and exact resolved scanner commit from the completed source run, and its independent rescan checks out that recorded commit even if the ref has moved. The publisher itself is checked out at the SHA for its own workflow invocation. Record both commits when investigating a run across a channel update.

## Rehearse a candidate

Use a consenting dedicated consumer with a protected `main`, normal required checks, and an existing `.lint-gate/policy.json` in `baseline` mode and `.lint-gate/baseline.json`. Retain its check requirements and App permission grants before and after the rehearsal. Use a separate rehearsal repository where a controlled failure or release would otherwise disrupt ordinary work.

1. Point protected `consumer-rehearsal-v1` at the candidate, using its owner-approved channel administration process. The candidate must already be a stable published GitHub release. The rehearsal channel is separate from the production channel.
2. Install the four files under `examples/lint-gate-compatibility` into `.github/workflows/` on the pilot's protected main, using the destination names in their first comments. Replace `PROVIDER_SHA` in the immutable caller with the full candidate SHA. Configure the pilot's existing `LINT_GATE_APP_ID` and `LINT_GATE_PRIVATE_KEY`. The App needs Checks write for the advisory result and Pull requests write for conversations. Contents write is only needed when the installation explicitly opts into thread resolution.
3. Open a PR containing a small source change that passes the existing policy and baseline. Wait for the default, report-override and immutable scanner workflows and the publisher workflow. All three scanner runs must execute on the same PR merge tree with the same base and head. Check the report override uploaded an artifact and the App published the advisory check on that head. The publisher must independently rescan the candidate using the exact scanner SHA from the override run.
4. Review the outcomes and save the IDs, base, candidate and head commits from the run summaries. Commit `.lint-gate/rehearsal.json` on pilot main using the shape below. The promotion verifier obtains the recorded runs through GitHub APIs and checks the caller files at the recorded base and merge commit. It confirms the existing baseline policy, scanner references, each real scan and immutable override, and the publisher's exact source run and App check. Do not retain tokens in this file.

```json
{
  "format_version": 1,
  "provider_sha": "REPLACE_WITH_40_CHARACTER_PROVIDER_SHA",
  "repository": "owner/pilot",
  "scans": {
    "default": {"run_id": 101, "pr": 1, "head": "HEAD_SHA", "base": "BASE_SHA", "candidate": "MERGE_SHA"},
    "override": {"run_id": 102, "pr": 1, "head": "HEAD_SHA", "base": "BASE_SHA", "candidate": "MERGE_SHA", "publish_report": true},
    "immutable": {"run_id": 103, "pr": 1, "head": "HEAD_SHA", "base": "BASE_SHA", "candidate": "MERGE_SHA"}
  },
  "publisher": {"run_id": 104, "source_run_id": 102, "app_id": 123}
}
```

Replace every SHA placeholder with a full lowercase 40-character commit ID and every ID with the actual positive integer. The verifier retains the recorded coordinates in the provider workflow summary. Artifacts and Actions logs are subject to repository retention, so export and retain the evidence needed for long-term replay under the repository's retention policy. The verifier fails when required logs or metadata are unavailable.

## Promote and roll back

The provider runs **Promote Lint Gate consumer channel** every three hours and on manual dispatch. Set `LINT_GATE_CHANNEL_PROMOTION_ENABLED=true` only after the pilot and branch protections are reviewed. Set `LINT_GATE_PILOT_REPOSITORY` to `owner/name`. For a private pilot, supply `LINT_GATE_PILOT_READ_TOKEN` with pilot Contents read, Actions read and Checks read. The job checks the latest stable release, requires a protected pilot main and verifies its evidence before minting the channel token. The channel App ID and key are provided as `LINT_GATE_CHANNEL_APP_ID` and `LINT_GATE_CHANNEL_PRIVATE_KEY`. Its installation requires Contents write and Workflows write on the provider, with bypass limited to the designated protected channel. Avoid placing these credentials in the pilot.

A successful verifier may advance the existing `consumer-v1` branch with a fast-forward to the verified release commit. A failed check, unavailable or stale evidence, absent branch, inaccessible credential, or diverged history leaves the ref unchanged. The job rechecks the pilot evidence commit immediately before minting the writer token. Inspect the workflow summary and the before/after ref SHAs after each promotion.

To pause automatic updates, set `LINT_GATE_CHANNEL_PROMOTION_ENABLED=false`. An authorized maintainer can roll the protected channel back to the last reviewed SHA using the repository's protected-ref recovery process. Record the old and restored SHAs, preserve the pilot settings, and rerun the three scanner scenarios and publisher on the restored commit. Re-enable promotion only when a newer release has fresh passing evidence. Consumers can always pin the exact previously recorded SHA while a channel is paused.

Initial creation of the protected refs, credentials, the actual hosted rehearsal, required-check preservation and a rollback drill require the repository owners. This document and the fixture do not claim those steps have run.
