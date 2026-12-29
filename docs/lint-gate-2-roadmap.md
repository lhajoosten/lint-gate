# Lint Gate 2.0 issue drafts

These are local drafts. No provider changes are required to read a report or reproduce the [offline qualification](lint-gate-2.md). Keep independent required checks and their thresholds in place while evaluating parity. Use one protected gate when equivalence has been demonstrated.

## P0 · Qualify the evidence producer and permission boundary

**Goal.** Make the existing detached-signature protocol safe to enforce on an untrusted pull request. The CLI currently verifies signed observations. It does not isolate a worker or determine who ran a command.

**Acceptance criteria**

- A reviewer can identify the exact CLI, collector, runtime image, dependency closure, plan, commit pair, signing identity, time budget and output limits used by each job. Validate these outside the candidate, including the path used to deliver each result. An untrusted worker cannot pick a different executable, replace the broker’s inputs, access a key or a sibling, or forge another job's completion. Do not sign a submitted JSON object on demand.
- Demonstrate a dedicated unprivileged, offline worker per job. Test missing executables, terminated compilers, changed policy, expired signer trust, wrong revision, missing coverage or contract suites, and output truncation. All must be incomplete. Use the existing healthy and defect fixtures to prove exit 0 and 1 through the protected entry point.
- Keep provider publishing and scanning isolated. Check Source and GitHub merge candidates, fork permissions, reruns, stale results and advisory updates on an explicitly authorized test system. Never put secrets in job logs, plans, artifacts or candidate builds.
- Before any hosted test, supply its resource list, duration, independent price quotation, maximum incremental cost and rollback plan for separate approval. No service is provisioned by this branch.

## P0 · Verify consumers and image contents before any release

**Goal.** Retire a required check only when its detections have an independently verified replacement.

**Acceptance criteria**

- Replay the original and new CLI on the same consumer commits, complete tests, dependencies and seeded diffs. Require identical baseline handling, policy provenance, coverage, contract evidence and severity or a reviewed stricter verdict. Inventory enabled rule IDs and assess every discrepancy with a human.
- Qualify ESLint 10.0.0 with the real legacy plugins, a typed project, warnings, fatal input, Unicode spans and intentional suppression. Exercise the original Dependency Cruiser 17.3.8 provider path with its pinned dependency tree. Verify the Product Tree type-aware and design-plugin jobs and Python sample with its complete approved Python environment. Keep those existing jobs required until this passes.
- Resolve Product Tree’s [48 missing migrations](../benchmarks/native/results/python_graph.json) explicitly. Preserve migration checks, the custom capability contract and the wildcard contracts. Require verified scope and an independent approved runner for executable contracts. Test package initializer deletion with and without external modules.
- Verify Rust 1.88 for package consumers and the protected image producer’s pinned compiler. Confirm the [licensing scope](../LICENSING.md), review compiler and base image notices, test the [staged files](image-notices.md) and run the actual image smoke checks. Keep release-managed version files unchanged until a breaking release is approved. Check remaining private consumer policies for C++ before removing the old pin.

## P1 · Compare native and custom detections in a read-only terminal

**Goal.** Add `lint-gate tui --report FILE [--before FILE]` behind an optional `tui` Cargo feature once Ratatui and its dependency set are available for offline review. The current offline cache lacks Ratatui.

**Acceptance criteria**

- Read bounded, versioned JSON only. Validate the supported report version, distinguish preview, incomplete, blocking and passing states and show provenance. Never execute commands, discover plugins, fetch remote data, run analysis, edit files or change a verdict.
- Display every required engine and suite, effective severity and native rule, location, message, dependency witness and relevant role or config explanation. Identify absent private plan details. Filter by severity and engine. Compare exact finding identities and show added, resolved and unchanged rows. Label incomparable policy or scope changes and avoid claiming fixes from incomplete reports.
- Support arrows and Tab, text search, a visible help key and an obvious exit. Offer readable monochrome output, no color-only distinctions and a plain-text fallback for non-interactive use. Escape terminal controls in all untrusted fields. Handle wide text, narrow windows, empty results and resize.
- Keep selection, filters and comparison in a deterministic model with snapshot tests. Exercise real PTYs for resize, Ctrl-C, ordinary exit, malformed input, panic and terminal restoration. Verify default builds and CI invocations have no terminal dependencies, startup work or output drift.

## P1 · Review narrower policies and expiring exceptions

**Goal.** Explain future policy changes without letting a pull request approve its own relaxation. Existing checks use the trusted base and preserve baseline semantics.

**Acceptance criteria**

- Show a machine-readable diff of engines, supported scopes, mappings, role edges, thresholds, native config digests and required test suites. Unknown config transformations need human review. Keep the enforced plan anchored to the protected revision and explain how a stricter policy would change the verdict.
- If an exception is needed, require a protected rule ID, engine version, exact path or boundary, stable finding identity, owner, reason, review reference and short expiration. Use a broker-attested evaluation instant. Reject ambiguous, expired, broader or self-approved exceptions. Never excuse incomplete analysis, invalid evidence or missing gates.
- Test the last valid instant and expiry, rename, copy, new defect on the same line, multiple worktrees, baseline reduction, signer rotation and deterministic replay at the same attested instant. Keep permanent data and time-dependent policy separate.

## P1 · Extend architecture only with proven resolution

**Goal.** Support more complex monorepos while retaining native graph semantics.

**Acceptance criteria**

- Resolve reviewed TypeScript path aliases and workspace packages through Dependency Cruiser, including type-only imports. Qualify multi-package Python and explicit namespace handling through Import Linter. Require exact ownership for every internal module. Unresolved, duplicate and unassigned cases remain incomplete.
- Compare maintained Rust graph tools on modules with aliases, re-exports, macros, tests, target-specific configuration and generated code. Require a reproducible mapping to source locations before implementing any new module rule. Keep Cargo crate policy independent. Unsupported configurations must be explicit.
- For cross-language calls, reuse HTTP implementation/client evidence and adapter scenarios. Extend only after a fixture shows drift missed by the native tools and current contract gate. Include a compatible evolution and a genuine breaking change. Return both ends of a mismatch and a stable contract ID. Do not infer API compatibility from directory names.

## P1 · Qualify module-level maintainability evidence

**Goal.** Identify a repeated change that reviewers miss when they only see individual callable findings. Keep the existing callable, complexity, nesting, duplication and baseline rules independently testable.

**Acceptance criteria**

- Establish a reviewed repository example where one responsibility changes in several handlers or adapters and a healthy control where intentionally independent implementations look similar. Measure the unique detection against native rules and the current token matcher before adding a new rule.
- Start with a read-only grouping of existing duplication pairs and changed callables under explicitly mapped modules. Include source spans, the dependency or shared contract that links the changes and stable identities across renames. Never infer a violation from a module name, raw size or count of imports alone.
- Prove deterministic ordering, identical cold and incremental groupings and no suppression of existing evidence. Keep grouping advisory until false positives and new detection have been reviewed. Require a separate versioned opt-in policy for any new blocking decision.

## P2 · Improve measured cost without losing coverage

**Goal.** Remove repeated work only when cold and incremental outcomes match.

**Acceptance criteria**

- Repeat the [benchmarks](../benchmarks/native/README.md) on an idle pinned machine with a full PR corpus. Isolate process startup, Git export, source parse, duplication budget, graph resolution, compiler work and verification. Include CPU, peak memory, sample spread, timeouts, tool versions and every warm and cold verdict.
- Consider a persistent read-only cache only if measurement warrants it. Its authenticated keys must include the complete content and dependency closure, paths, policy and baseline, package locks, templates, engine and rule versions, platform, compiler flags, runtime identity and scope. No candidate cache claim can grant a pass. Fall back to an uncached full scan for uncertainty or corruption.
- Differentially test renames, deletes, copies, generated files, exclusions, unchanged importing files, transitive dependency changes, baseline and config edits, invalid cache entries, worktree collisions, cycles, parallel ordering and every analysis budget. Keep duplication comparisons global unless equivalent incremental results are proven.
