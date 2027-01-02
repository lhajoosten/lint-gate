# Changelog

<!-- release-log:pending:v1 sha256:62e6a04c819cc7ae795011be4b388124f6df6f4b358ea5d2b73abef9f14c1341 -->

## v1.0.0

Release: v1.0.0 - (2027-01-02)

### Summary

This release includes 5 features, 3 fixes, 5 documentation changes and 6 maintenance changes.

### What changed

#### Features

- feat(check): qualify native engines and add an optional terminal report viewer ([#181](https://source.tanstack.com/@lhajoosten/lint-gate/pull/181), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- feat(feedback): reconcile PR discussions per verified workflow run ([#184](https://source.tanstack.com/@lhajoosten/lint-gate/pull/184), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- feat(feedback): recover native cancellation and reconnect runs ([#190](https://source.tanstack.com/@lhajoosten/lint-gate/pull/190), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- feat(feedback): ship verified App publishers in v1.0.0-rc.4 ([#193](https://source.tanstack.com/@lhajoosten/lint-gate/pull/193), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- feat(source): qualify visible App checks for release repositories ([#195](https://source.tanstack.com/@lhajoosten/lint-gate/pull/195), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))

#### Bugfixes

- fix(source): resolve frozen pnpm dependencies in protected architecture checks ([#182](https://source.tanstack.com/@lhajoosten/lint-gate/pull/182), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- fix(feedback): verify GitHub target workflow completions against both revisions ([#185](https://source.tanstack.com/@lhajoosten/lint-gate/pull/185), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- fix(feedback): recognize verified cancelled Source runs ([#187](https://source.tanstack.com/@lhajoosten/lint-gate/pull/187), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))

#### Documentation

- docs: refresh project banner ([#175](https://source.tanstack.com/@lhajoosten/lint-gate/pull/175), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- docs(governance): standardize Source repository governance ([#176](https://source.tanstack.com/@lhajoosten/lint-gate/pull/176), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- docs(release): document published RC2 and native reporting ([#189](https://source.tanstack.com/@lhajoosten/lint-gate/pull/189), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- docs(release): document Lint Gate RC3 preview ([#192](https://source.tanstack.com/@lhajoosten/lint-gate/pull/192), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- docs(release): pin RC4 and explain trusted feedback delivery ([#194](https://source.tanstack.com/@lhajoosten/lint-gate/pull/194), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))

#### Maintenance

- chore: pin Rolling Release v1.3.3 ([#178](https://source.tanstack.com/@lhajoosten/lint-gate/pull/178), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- chore(release): prepare v0.12.0 ([#183](https://source.tanstack.com/@lhajoosten/lint-gate/pull/183), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- chore(release): prepare v1.0.0-rc.1 ([#186](https://source.tanstack.com/@lhajoosten/lint-gate/pull/186), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- chore(release): prepare v1.0.0-rc.2 ([#188](https://source.tanstack.com/@lhajoosten/lint-gate/pull/188), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- chore(release): prepare v1.0.0-rc.3 ([#191](https://source.tanstack.com/@lhajoosten/lint-gate/pull/191), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))
- ci(release): verify Lint Gate originals with the RR v2.1.1 caller ([#196](https://source.tanstack.com/@lhajoosten/lint-gate/pull/196), by [@lhajoosten](https://source.tanstack.com/@lhajoosten))

**Full changelog**: [v0.11.1...v1.0.0](https://source.tanstack.com/@lhajoosten/lint-gate/compare/v0.11.1...v1.0.0)

## v1.0.0-rc.4

- Publish a separate GitHub App check for merge decisions and keep advisory results visible. Reject missing, stale and cancelled evidence and reconcile retries against the original run.
- Report completed Source runs through an authenticated App writer. The GitHub and Source canary listeners require the Galaxy Book to stay online. Installing the CLI or image alone does not start a listener.
- Keep existing required checks enabled. See [feedback setup](docs/run-discussions.md) for the operator and repository requirements.

## v1.0.0-rc.3

- Recover cancelled Azure validation runs from the provider's recorded Verify attempt, including cancellations before the job started.
- Recover observable hidden Source runs after reconnecting and retain previously recorded results. A separate trusted writer delivers comments, and the required check still controls merging. [#190](https://source.tanstack.com/@lhajoosten/lint-gate/pull/190)

## v1.0.0-rc.2

- Recognize native Source cancellations when the verified scan job, attempt, head and base match. Missing evidence still blocks approval. [#187](https://source.tanstack.com/@lhajoosten/lint-gate/pull/187)
- A [connected trusted observer](docs/run-discussions.md) can dispatch Source feedback automatically. App-only delivery and cancellations without an observable scan job remain unsupported. The independent required check still controls merging.

## v1.0.0-rc.1

This prerelease includes the changes prepared for v0.12.0 below. The last published stable version is v0.11.1. C++ and header scanning have been removed. Keep an independent check in place before migrating.

- Reconcile one discussion per verified workflow run. A retry updates its own result and retains earlier discussions. Required provider checks still decide merge eligibility. [#184](https://source.tanstack.com/@lhajoosten/lint-gate/pull/184)
- Bind GitHub target workflow feedback to the exact base, head, attempt and check. Accept genuine zero-line coverage reports. [#185](https://source.tanstack.com/@lhajoosten/lint-gate/pull/185)
- Automatic GitHub and Azure feedback requires separately configured trusted writers. Azure's in-job writer cannot report cancellation before it starts. Source enforcement is automatic, but discussion delivery requires independent manual dispatch. The protected Source job token cannot read the hidden runs or discussion history required for polling.

See the [RC installation and provider examples](README.md#try-v100-rc1) and [reporting requirements](docs/run-discussions.md).

## v0.12.0 (prepared, unpublished)

### Breaking change

- C++ and header analysis has been removed. Explicit C++ settings now exit 2. Keep v0.11.1 pinned until an independent check covers those files, then remove the retired settings. Rust, TypeScript, TSX and Python remain supported. [#177](https://source.tanstack.com/@lhajoosten/lint-gate/pull/177)

### Checks and review

- Use `lint-gate check` to verify required native analysis and signed test evidence against the trusted base. Preview effective Clean Architecture and modular boundaries with `check --plan`. Native engines run separately. [#177](https://source.tanstack.com/@lhajoosten/lint-gate/pull/177)
- Preserve ESLint parser locations when analysis is incomplete. Build with `--features tui` to review and compare saved reports offline. The default image omits terminal dependencies and now makes distribution notices readable by its non-root user. [#181](https://source.tanstack.com/@lhajoosten/lint-gate/pull/181)
- Protected Source scans can resolve separately approved frozen pnpm snapshots on Linux x86-64 glibc. The resolver checks ESM exports and verifies the active Oxc binding before accepting known platform alternatives. Missing imports still fail closed. [#182](https://source.tanstack.com/@lhajoosten/lint-gate/pull/182)

### Repository maintenance

- Refresh the [project banner](https://source.tanstack.com/@lhajoosten/lint-gate/pull/175), standardize [Source repository governance](https://source.tanstack.com/@lhajoosten/lint-gate/commit/80519ccd65c76f5d934f7beafaed29d84ae59ed6) and pin [Rolling Release v1.3.3](https://source.tanstack.com/@lhajoosten/lint-gate/pull/178).

## v0.11.1

### 🐛 Fixes

- publish reviewed releases and verify Docker Hub delivery ([#169](https://source.tanstack.com/@lhajoosten/lint-gate/pull/169)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- separate protected image builds from Docker Hub delivery ([#170](https://source.tanstack.com/@lhajoosten/lint-gate/pull/170)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- publish verified release images with one command ([#171](https://source.tanstack.com/@lhajoosten/lint-gate/pull/171)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- stage the pinned Lint Gate scanner for offline bot checks ([#173](https://source.tanstack.com/@lhajoosten/lint-gate/pull/173)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

### 📚 Documentation

- add verified architecture diagram ([#168](https://source.tanstack.com/@lhajoosten/lint-gate/pull/168)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

### 🔧 Internal maintenance

- use one shared Rolling Release workflow ([#174](https://source.tanstack.com/@lhajoosten/lint-gate/pull/174)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

## v0.11.0

### ✨ Features

- add native Lint Gate pilot integration ([#155](https://source.tanstack.com/@lhajoosten/lint-gate/pull/155)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- wire the isolated Lint Gate pilot service ([#157](https://source.tanstack.com/@lhajoosten/lint-gate/pull/157)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

### 🐛 Fixes

- bind advisory writes to one approved picked target ([#158](https://source.tanstack.com/@lhajoosten/lint-gate/pull/158)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- compare architecture violations across committed trees ([#160](https://source.tanstack.com/@lhajoosten/lint-gate/pull/160)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- support TypeScript tuple labels and inline import queries ([#161](https://source.tanstack.com/@lhajoosten/lint-gate/pull/161)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- restore release previews and retire the legacy input log ([#162](https://source.tanstack.com/@lhajoosten/lint-gate/pull/162)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- verify refreshed drafts against both release plans ([#167](https://source.tanstack.com/@lhajoosten/lint-gate/pull/167)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

### 📚 Documentation

- refresh the Lint Gate header ([#166](https://source.tanstack.com/@lhajoosten/lint-gate/pull/166)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

### 🔧 Internal maintenance

- Update clap from 4.5.50 to 4.6.10 ([#153](https://source.tanstack.com/@lhajoosten/lint-gate/pull/153)) by [@up-keep-bot&#91;bot&#93;](https://source.tanstack.com/@up-keep-bot%5Bbot%5D)
- update the isolated pnpm resolver to 12.31.0 ([#156](https://source.tanstack.com/@lhajoosten/lint-gate/pull/156)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- enforce strict lint and add read-only project reports ([#159](https://source.tanstack.com/@lhajoosten/lint-gate/pull/159)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- prepare verified native release drafts on protected main ([#163](https://source.tanstack.com/@lhajoosten/lint-gate/pull/163)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)
- prepare Docker Hub revision tags and image descriptions ([#165](https://source.tanstack.com/@lhajoosten/lint-gate/pull/165)) by [@lhajoosten](https://source.tanstack.com/@lhajoosten)

## v0.10.0

### ✨ Features

- install dependencies and report incomplete scans ([#149](https://github.com/lhajoosten/lint-gate/pull/149)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- retire completed history recovery ([#151](https://github.com/lhajoosten/lint-gate/pull/151)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.9.2...v0.10.0](https://github.com/lhajoosten/lint-gate/compare/v0.9.2...v0.10.0)

## v0.9.2

### 🐛 Fixes

- support conversation publishing for architecture reports &#40;v4&#41; ([#146](https://github.com/lhajoosten/lint-gate/pull/146)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- recover Rolling Release from the v0.9.1 baseline ([#144](https://github.com/lhajoosten/lint-gate/pull/144)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.9.1...v0.9.2](https://github.com/lhajoosten/lint-gate/compare/v0.9.1...v0.9.2)

## v0.9.1

### 🔧 Internal maintenance

- Republish the v0.9.0 source from the rewritten main history to establish a new release baseline.

## v0.9.0

### ✨ Features

- support C++ source and header complexity ([#132](https://github.com/lhajoosten/lint-gate/pull/132)) by [@lhajoosten](https://github.com/lhajoosten)
- add modified C++ cyclomatic complexity ([#137](https://github.com/lhajoosten/lint-gate/pull/137)) by [@lhajoosten](https://github.com/lhajoosten)
- detect complex C++ conditional expressions ([#138](https://github.com/lhajoosten/lint-gate/pull/138)) by [@lhajoosten](https://github.com/lhajoosten)
- report control flow hidden in C++ macros ([#139](https://github.com/lhajoosten/lint-gate/pull/139)) by [@lhajoosten](https://github.com/lhajoosten)
- report excessive C++ boolean parameters ([#140](https://github.com/lhajoosten/lint-gate/pull/140)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.8.1...v0.9.0](https://github.com/lhajoosten/lint-gate/compare/v0.8.1...v0.9.0)

## v0.8.1

### 🐛 Fixes

- rescan architecture and enable maintenance defaults ([#129](https://github.com/lhajoosten/lint-gate/pull/129)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- pin the scanner and App publisher to v0.8.0 ([#123](https://github.com/lhajoosten/lint-gate/pull/123)) by [@lhajoosten](https://github.com/lhajoosten)
- pin the reusable Lint Gate caller to v0.8.0 ([#125](https://github.com/lhajoosten/lint-gate/pull/125)) by [@lhajoosten](https://github.com/lhajoosten)
- upgrade Rolling Release to v1.1.0 ([#126](https://github.com/lhajoosten/lint-gate/pull/126)) by [@lhajoosten](https://github.com/lhajoosten)
- pin upkeep v0.11.0 ([#128](https://github.com/lhajoosten/lint-gate/pull/128)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.8.0...v0.8.1](https://github.com/lhajoosten/lint-gate/compare/v0.8.0...v0.8.1)

## v0.8.0

### ✨ Features

- show finding comparisons in PR comments ([#112](https://github.com/lhajoosten/lint-gate/pull/112)) by [@lhajoosten](https://github.com/lhajoosten)
- explain complexity scores in PR findings ([#114](https://github.com/lhajoosten/lint-gate/pull/114)) by [@lhajoosten](https://github.com/lhajoosten)
- suggest reductions for improved PR findings ([#116](https://github.com/lhajoosten/lint-gate/pull/116)) by [@lhajoosten](https://github.com/lhajoosten)
- combine source checks and changed-line coverage ([#118](https://github.com/lhajoosten/lint-gate/pull/118)) by [@lhajoosten](https://github.com/lhajoosten)
- check nesting depth and parameter counts ([#121](https://github.com/lhajoosten/lint-gate/pull/121)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- verify App resolution against the mutation result ([#107](https://github.com/lhajoosten/lint-gate/pull/107)) by [@lhajoosten](https://github.com/lhajoosten)
- document signed scanner and App publisher upgrades ([#110](https://github.com/lhajoosten/lint-gate/pull/110)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- pin the reusable Lint Gate caller to v0.7.0 ([#105](https://github.com/lhajoosten/lint-gate/pull/105)) by [@lhajoosten](https://github.com/lhajoosten)
- pin the scanner and App publisher to signed v0.7.0 ([#109](https://github.com/lhajoosten/lint-gate/pull/109)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.7.0...v0.8.0](https://github.com/lhajoosten/lint-gate/compare/v0.7.0...v0.8.0)

## v0.7.0

### ✨ Features

- run the signed release image in a reusable PR workflow ([#102](https://github.com/lhajoosten/lint-gate/pull/102)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- pin Rolling Release workflows to v1.0.0 ([#103](https://github.com/lhajoosten/lint-gate/pull/103)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.6.0...v0.7.0](https://github.com/lhajoosten/lint-gate/compare/v0.6.0...v0.7.0)

## v0.6.0

### ✨ Features

- run lint-gate from signed images with optional PR summaries ([#99](https://github.com/lhajoosten/lint-gate/pull/99)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.5.1...v0.6.0](https://github.com/lhajoosten/lint-gate/compare/v0.5.1...v0.6.0)

## v0.5.1

### 🐛 Fixes

- use renamed bot secrets ([#95](https://github.com/lhajoosten/lint-gate/pull/95)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- inventory dependencies with Upkeep v0.8.0 ([#92](https://github.com/lhajoosten/lint-gate/pull/92)) by [@lhajoosten](https://github.com/lhajoosten)
- require scoped pull request titles ([#94](https://github.com/lhajoosten/lint-gate/pull/94)) by [@lhajoosten](https://github.com/lhajoosten)
- pin Rolling Release workflows to v0.12.1 ([#96](https://github.com/lhajoosten/lint-gate/pull/96)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.5.0...v0.5.1](https://github.com/lhajoosten/lint-gate/compare/v0.5.0...v0.5.1)

## v0.5.0

### ✨ Features

- validate consumer contract evidence ([#83](https://github.com/lhajoosten/lint-gate/pull/83)) by [@lhajoosten](https://github.com/lhajoosten)
- gate protected consumer channel promotion ([#84](https://github.com/lhajoosten/lint-gate/pull/84)) by [@lhajoosten](https://github.com/lhajoosten)
- add opt-in dependency-cruiser architecture checks ([#85](https://github.com/lhajoosten/lint-gate/pull/85)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- align the App publisher with the scanner revision ([#79](https://github.com/lhajoosten/lint-gate/pull/79)) by [@lhajoosten](https://github.com/lhajoosten)
- clear strict findings and audit App thread resolution ([#82](https://github.com/lhajoosten/lint-gate/pull/82)) by [@lhajoosten](https://github.com/lhajoosten)
- enable automatic resolution for the Lint Gate App ([#86](https://github.com/lhajoosten/lint-gate/pull/86)) by [@lhajoosten](https://github.com/lhajoosten)
- run release metadata checks on pull requests ([#87](https://github.com/lhajoosten/lint-gate/pull/87)) by [@lhajoosten](https://github.com/lhajoosten)
- resolve opted-in obsolete App threads ([#88](https://github.com/lhajoosten/lint-gate/pull/88)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- configure strict Lint Gate rules ([#81](https://github.com/lhajoosten/lint-gate/pull/81)) by [@lhajoosten](https://github.com/lhajoosten)
- cache Cargo builds in the quality job ([#90](https://github.com/lhajoosten/lint-gate/pull/90)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.4.0...v0.5.0](https://github.com/lhajoosten/lint-gate/compare/v0.4.0...v0.5.0)

## v0.4.0

### ✨ Features

- support automatic scans and .lint-gate configuration ([#75](https://github.com/lhajoosten/lint-gate/pull/75)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- simplify baseline validation and migrate policy paths ([#76](https://github.com/lhajoosten/lint-gate/pull/76)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- adopt Rolling Release v0.10.2 ([#77](https://github.com/lhajoosten/lint-gate/pull/77)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.3.0...v0.4.0](https://github.com/lhajoosten/lint-gate/compare/v0.3.0...v0.4.0)

## v0.3.0

### ✨ Features

- flag empty catch-all handlers ([#63](https://github.com/lhajoosten/lint-gate/pull/63)) by [@lhajoosten](https://github.com/lhajoosten)
- preview policy and baseline changes ([#64](https://github.com/lhajoosten/lint-gate/pull/64)) by [@lhajoosten](https://github.com/lhajoosten)
- add opt-in callable body line limits ([#68](https://github.com/lhajoosten/lint-gate/pull/68)) by [@lhajoosten](https://github.com/lhajoosten)
- add opt-in Python cognitive complexity ([#69](https://github.com/lhajoosten/lint-gate/pull/69)) by [@lhajoosten](https://github.com/lhajoosten)
- gate changed lines using consumer LCOV ([#70](https://github.com/lhajoosten/lint-gate/pull/70)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- parse borrows of variables named raw ([#71](https://github.com/lhajoosten/lint-gate/pull/71)) by [@lhajoosten](https://github.com/lhajoosten)
- measure startup and rehearse a verified binary ([#72](https://github.com/lhajoosten/lint-gate/pull/72)) by [@lhajoosten](https://github.com/lhajoosten)
- use Rolling Release v0.10.1 ([#73](https://github.com/lhajoosten/lint-gate/pull/73)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- track the pull request template ([#67](https://github.com/lhajoosten/lint-gate/pull/67)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- make pull request release context optional ([#66](https://github.com/lhajoosten/lint-gate/pull/66)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.2.0...v0.3.0](https://github.com/lhajoosten/lint-gate/compare/v0.2.0...v0.3.0)

## v0.2.0

### ✨ Features

- publish advisory Lint Gate checks with a GitHub App ([#31](https://github.com/lhajoosten/lint-gate/pull/31)) by [@lhajoosten](https://github.com/lhajoosten)
- configure per-rule severity ([#34](https://github.com/lhajoosten/lint-gate/pull/34)) by [@lhajoosten](https://github.com/lhajoosten)
- propose safe baseline reductions ([#36](https://github.com/lhajoosten/lint-gate/pull/36)) by [@lhajoosten](https://github.com/lhajoosten)
- compare lint findings across pull requests ([#40](https://github.com/lhajoosten/lint-gate/pull/40)) by [@lhajoosten](https://github.com/lhajoosten)
- publish severity-aware review conversations ([#42](https://github.com/lhajoosten/lint-gate/pull/42)) by [@lhajoosten](https://github.com/lhajoosten)
- flag control flow that exits finally blocks ([#59](https://github.com/lhajoosten/lint-gate/pull/59)) by [@lhajoosten](https://github.com/lhajoosten)
- add actionable terminal scan reports ([#61](https://github.com/lhajoosten/lint-gate/pull/61)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- enable blocking lint conversations ([#45](https://github.com/lhajoosten/lint-gate/pull/45)) by [@lhajoosten](https://github.com/lhajoosten)
- reconcile denied review-thread resolutions ([#58](https://github.com/lhajoosten/lint-gate/pull/58)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- add a Lint Gate banner to the README ([#27](https://github.com/lhajoosten/lint-gate/pull/27)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- verify tagged releases for GitHub Marketplace ([#32](https://github.com/lhajoosten/lint-gate/pull/32)) by [@lhajoosten](https://github.com/lhajoosten)
- restore the App pilot with a pinned reusable scanner ([#35](https://github.com/lhajoosten/lint-gate/pull/35)) by [@lhajoosten](https://github.com/lhajoosten)
- cover interacting syntax in CLI fixtures ([#39](https://github.com/lhajoosten/lint-gate/pull/39)) by [@lhajoosten](https://github.com/lhajoosten)
- validate Conventional Commit PR titles ([#41](https://github.com/lhajoosten/lint-gate/pull/41)) by [@lhajoosten](https://github.com/lhajoosten)
- port GitHub tooling to Rust ([#44](https://github.com/lhajoosten/lint-gate/pull/44)) by [@lhajoosten](https://github.com/lhajoosten)
- benchmark exact pairs on pinned and repetitive inputs ([#60](https://github.com/lhajoosten/lint-gate/pull/60)) by [@lhajoosten](https://github.com/lhajoosten)
- prepare the Rolling Release v0.10.0 cutover ([#62](https://github.com/lhajoosten/lint-gate/pull/62)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.1.1...v0.2.0](https://github.com/lhajoosten/lint-gate/compare/v0.1.1...v0.2.0)

## v0.1.1 (2026-11-22)

### 👷 Continuous integration

- Apply Rolling Release v2 to future releases while preserving exact verification of the existing release history&#46; ([#20](https://github.com/lhajoosten/lint-gate/pull/20)) by [&#64;lhajoosten](https://github.com/lhajoosten)

Full changelog: [v0&#46;1&#46;0&#8230;e675f6bc6a6187e7851e5c77bad8b0a080e065d2](https://github.com/lhajoosten/lint-gate/compare/v0.1.0...e675f6bc6a6187e7851e5c77bad8b0a080e065d2) (captured source).

<!-- release-log:pending:end -->

## v0.1.0 (2026-11-22)

Initial release of the captured repository state.

> Historical entries predate onboarding and may lack current release metadata. Review their sources and breaking warnings; no missing impact or migration instructions are inferred.

### ✨ Features

- Add a Tree&#45;sitter complexity CLI and GitHub Action&#46; ([#2](https://github.com/lhajoosten/lint-gate/pull/2)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Add TypeScript and TSX cognitive complexity scoring&#46; ([#5](https://github.com/lhajoosten/lint-gate/pull/5)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Detect exact token duplication in TypeScript and TSX&#46; ([#8](https://github.com/lhajoosten/lint-gate/pull/8)) by [&#64;lhajoosten](https://github.com/lhajoosten)

### 📜 Historical changes

- &#91;historical commit&#93; docs&#58; publish lint&#45;action project spec ([21e9907854c2](https://github.com/lhajoosten/lint-gate/commit/21e9907854c25f24062ddb0c399600bb7f360843))
  - Historical context unavailable; review the linked source.

<details>
<summary>🔧 Internal maintenance</summary>

- Add dry&#45;run Release Log automation&#46; ([#3](https://github.com/lhajoosten/lint-gate/pull/3)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Document the Release Log provider&#45;boundary pilot&#46; ([#9](https://github.com/lhajoosten/lint-gate/pull/9)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Separate read&#45;only Release Log previews from release writes&#46; ([#12](https://github.com/lhajoosten/lint-gate/pull/12)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Enable rolling release proposals for lint&#45;gate&#46; ([#13](https://github.com/lhajoosten/lint-gate/pull/13)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Switch the release workflow to the rolling&#45;release repository path&#46; ([#14](https://github.com/lhajoosten/lint-gate/pull/14)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Add an advisory complexity report&#46; ([#15](https://github.com/lhajoosten/lint-gate/pull/15)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Use the shared Rolling Release write default&#46; ([#17](https://github.com/lhajoosten/lint-gate/pull/17)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Provide a reusable source complexity workflow&#46; ([#18](https://github.com/lhajoosten/lint-gate/pull/18)) by [&#64;lhajoosten](https://github.com/lhajoosten)
- Use the shared Rolling Release workflow for Lint Gate&#46; ([#19](https://github.com/lhajoosten/lint-gate/pull/19)) by [&#64;lhajoosten](https://github.com/lhajoosten)

</details>

