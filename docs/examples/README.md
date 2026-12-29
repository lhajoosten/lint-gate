# Lint Gate workflow examples

- [TanStack Source](../../examples/source) has native scanner and check examples.
  See [Source integration](../source-integration.md) for the trust and rollout model.
- [GitHub Actions](../../examples/consumer) has a pinned reusable-workflow caller
  and policy. The [container workflow](../../examples/container.yml) is the
  direct adapter example. The [App check guide](../github-app-check.md) covers the
  scanner and publisher pair. The two former self-consumer callers
  ([scanner](github/own-source-complexity.yml), [publisher](github/own-app-check.yml))
  illustrate that pairing. Review and update provider references for your target.
- [Timing rehearsal](github/timing-rehearsal.yml) records the historical
  GitHub benchmark workflow. See [the benchmark notes](../../benchmarks/timing/README.md)
  for its inputs and purpose.

The reusable scanner, publisher and signed release workflows keep their
published paths. This repository uses Source for development.
