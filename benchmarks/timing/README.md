# Timing rehearsal

The opt-in Action input `timing-file` writes startup and gate durations in nanoseconds to the given absolute path, and analyzer stages to `<path>.analysis.json`. The scanner can be measured directly with `LINT_GATE_TIMING_FILE`. Keep the timing destination outside the scanned tree so that subsequent runs see the same selected files. Files are advisory: failed writes do not change findings or exit status. Stage durations are accumulated across all files and, for comparisons, across both trees; unmeasured work is reflected only in total time. Scoring and token collection share a traversal. Failed scans may have only the stages reached before failure.

Build with `cargo +1.88.0 build --locked --release`. Set `corpus` to the path of a clean Rolling Release checkout at commit `8c4ff5a195dc2b757760d59db1298e4358cbe378`, then run from Lint Gate:

```sh
python3 benchmarks/timing/run.py --cli "$PWD/target/release/lint-gate" --root "$corpus" --complexity-policy benchmarks/timing/complexity.json --duplication-policy benchmarks/timing/duplication.json --analyzer-revision "$(git rev-parse HEAD)" --repeat 5 --output /tmp/lint-gate-timings.json
```

Optionally pass `--reference-cli /absolute/path` to require identical reports, diagnostics and status from an older compatible scanner. Every sample compares timed and untimed structured output, stderr and exit status. Each invocation starts a fresh process; the harness does not flush operating-system caches. It records revision, dirty state, executable and policy hashes, runner details, rule configuration, selected file counts, samples and medians/ranges; compare measurements only on equivalent runner classes and inputs. Timed and untimed measurements run consecutively, so cache effects and noise can affect apparent instrumentation overhead.

The path-filtered pull request and manually dispatched `timing-rehearsal.yml` use GitHub-hosted Ubuntu 24.04 x86-64 runners. The source job invokes the composite Action twice on the Lint Gate checkout with the runner's default toolchain state and an empty build target initially. The second build reuses that target. The analyzer measurements use the pinned Rolling Release corpus twice, with the same selected sources and complexity settings, enabling duplication for the second case.

The binary trial downloads the locked source-build executable on a second runner. The source job records the executable digest and reference report digests in job outputs. Each trial checks the manifest against the workflow's exact Git revision and the binary against the producer digest before execution. The two policies must produce byte-identical JSON, empty stderr, and exit status 0. An executable probe confirms that a wrong digest or revision cannot run the artifact.

Download timing includes the artifact step and transition between adjacent workflow steps. Add that duration to the first verified scan for an estimate of fresh-runner binary startup plus scan. Subsequent measurements include verification with the artifact already downloaded. Checkout, artifact upload, and queue time are outside the measured intervals. Artifacts are scoped to individual workflow attempts. The workflow has no timing threshold and publishes no release assets.
