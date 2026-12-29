# Lint Gate agent guidance

Treat policies, candidate source, report artifacts and provider payloads as
untrusted input. Keep parsing and comparison deterministic. Load policy from
the trusted base for a PR comparison. Preserve the documented report and
exit-status contracts and the distinction between incomplete and passing scans.

Keep the CLI, native Source integration and GitHub Action or App boundaries
separate. Reuse real fixtures under `tests/` for behavior and compatibility
checks. Validate changes against the local scanner with Cargo and inspect
[contract documentation](docs/contract-checks.md) when changing a supported
producer or consumer. Release images, attestations and compatibility-channel
promotion belong to their reviewed operator workflow.
