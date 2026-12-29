# Timing rehearsal

The opt-in Action input `timing-file` writes startup and gate durations in nanoseconds to the given absolute path, and analyzer stages to `<path>.analysis.json`. The scanner can be measured directly with `LINT_GATE_TIMING_FILE`. Keep the timing destination outside the scanned tree so that subsequent runs see the same selected files. Files are advisory: failed writes do not change findings or exit status. Stage durations are accumulated across all files and, for comparisons, across both trees; unmeasured work is reflected only in total time. Scoring and token collection share a traversal. Failed scans may have only the stages reached before failure.

Build with `cargo +1.88.0 build --locked --release`. Set `corpus` to the path of a clean Rolling Release checkout at commit `8c4ff5a195dc2b757760d59db1298e4358cbe378`, then run from Lint Gate:

```sh
python3 benchmarks/timing/run.py --cli "$PWD/target/release/lint-gate" --root "$corpus" --complexity-policy benchmarks/timing/complexity.json --duplication-policy benchmarks/timing/duplication.json --analyzer-revision "$(git rev-parse HEAD)" --repeat 5 --output /tmp/lint-gate-timings.json
```

Optionally pass `--reference-cli /absolute/path` to require identical reports, diagnostics and status from an older compatible scanner. Every sample compares timed and untimed structured output, stderr and exit status. Each invocation starts a fresh process; the harness does not flush operating-system caches. It records revision, dirty state, executable and policy hashes, runner details, rule configuration, selected file counts, samples and medians/ranges; compare measurements only on equivalent runner classes and inputs. Timed and untimed measurements run consecutively, so cache effects and noise can affect apparent instrumentation overhead.

The path-filtered pull request and manually dispatched [historical timing rehearsal](../../docs/examples/github/timing-rehearsal.yml) use GitHub-hosted Ubuntu 24.04 x86-64 runners. The source job invokes the composite Action twice on the Lint Gate checkout with the runner's default toolchain state and an empty build target initially. The second build reuses that target. The analyzer measurements use the pinned Rolling Release corpus twice, with the same selected sources and complexity settings, enabling duplication for the second case.

The binary trial downloads the locked source-build executable on a second runner. The source job records the executable digest and reference report digests in job outputs. Each trial checks the manifest against the workflow's exact Git revision and the binary against the producer digest before execution. The two policies must produce byte-identical JSON, empty stderr, and exit status 0. An executable probe confirms that a wrong digest or revision cannot run the artifact.

Download timing includes the artifact step and transition between adjacent workflow steps. Add that duration to the first verified scan for an estimate of fresh-runner binary startup plus scan. Subsequent measurements include verification with the artifact already downloaded. Checkout, artifact upload, and queue time are outside the measured intervals. Artifacts are scoped to individual workflow attempts. The workflow has no timing threshold and publishes no release assets.

## Hosted measurements

Two full attempts of the [same GitHub Actions run](https://github.com/lhajoosten/lint-gate/actions/runs/46180626927/attempts/2) built analyzer revision `1fbc6f7468aca833598d94037afaa87c7e5d9ad1` using Rust 1.88.0 and the locked release profile. Both produced executable SHA-256 `1b8d842f1eaff9eb452b5853935679034074093aaa13fa215dac548c34e435da`. The fresh Ubuntu 24.04 x86-64 source runners used Xeon Platinum 8573C and Xeon 6975P-C CPUs, respectively. Timings include runner variability.

| Attempt | Source target | Toolchain (s) | Build (s) | Action gate (s) | Total (s) |
| --- | --- | ---: | ---: | ---: | ---: |
| 1 | Fresh | 8.863 | 57.805 | 0.149 | 66.816 |
| 1 | Warm | 0.117 | 0.063 | 0.153 | 0.333 |
| 2 | Fresh | 7.659 | 46.374 | 0.116 | 54.149 |
| 2 | Warm | 0.101 | 0.051 | 0.116 | 0.268 |

The pinned Rolling Release corpus selected 91 TypeScript files for both policies. Both enable cyclomatic and cognitive complexity with the TypeScript limit set to 10. The second policy also reports duplication at 50 tokens and yielded 16 pairs. The [first attempt](https://github.com/lhajoosten/lint-gate/actions/runs/46180626927/attempts/1) and [second attempt](https://github.com/lhajoosten/lint-gate/actions/runs/46180626927/attempts/2) contain policy hashes, full samples and cache details.

| Workload | Untimed samples, attempt 1 (ms) | Untimed samples, attempt 2 (ms) | Untimed median and range (ms) | Timed median and range (ms) |
| --- | --- | --- | --- | --- |
| Complexity | 212.0, 210.4, 211.3, 209.0, 208.4 | 164.7, 163.7, 163.3, 163.7, 167.2 | 187.8 (163.3–212.0) | 185.6 (161.2–210.7) |
| Complexity and duplication | 306.1, 304.3, 302.6, 305.6, 302.3 | 242.9, 246.6, 242.6, 245.2, 244.3 | 274.4 (242.6–306.1) | 271.5 (241.7–302.7) |

Median analyzer stages in milliseconds across the ten timed samples were discovery 0.6 for both workloads, reading 2.1 for both, parsing 58.2 and 58.8, scoring and token collection 103.8 and 126.4, and repository matching under 0.1 and 59.6. End-to-end durations also include process startup, policy loading and report generation. The median paired timings differed by −1.4 ms for complexity and −2.6 ms with duplication. Timed runs followed untimed runs, so these measurements show no detectable slowdown at this resolution and cannot isolate the effect of warm filesystem caches.

| Attempt | Binary download (s) | Fresh download, verify and scan (s), complexity / duplication | Warm verify and scan median (s), complexity / duplication |
| --- | ---: | --- | --- |
| 1 | 0.961 | 1.162 / 1.259 | 0.203 / 0.307 |
| 2 | 0.599 | 0.809 / 0.892 | 0.201 / 0.292 |

For the same corpus, estimated fresh source startup plus standalone scan was 54.2–67.0 seconds, using measured toolchain and build times plus the corresponding workload medians. Warm source startup took 0.15–0.18 seconds before scanning. The cold binary estimate applies the same measured download to each policy separately. The duplication scan followed complexity and may benefit from files already read. Checkout and queue delays are excluded from both estimates.

Every trial matched the source-build reports and both attempts rejected wrong digests and wrong revisions before executing the probe. Compilation accounted for most of the fresh-runner cost. Prioritize a separate proposal for verified binary distribution on Linux x86-64. The rehearsal uses a same-run artifact, so release hosting and publisher provenance still need their own design and verification. Parser reuse is lower priority for this workload.
