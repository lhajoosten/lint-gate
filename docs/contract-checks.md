# Consumer contract checks

These opt-in checks validate evidence produced by consumer-owned integration tests. They read policies from the exact base commit and reject stale or incomplete evidence. Ordinary source scans need no contract configuration. The producer must exercise the exact candidate and record its full commit ID. A revision field is producer evidence, not proof that the tests ran honestly. Protect the workflow and evidence transport from candidate-controlled modification.

## HTTP failure responses

Check in `.lint-gate/http-contract.json` on the base branch. Each named scenario declares an expected HTTP status, media type, required string discriminator and schema. This example uses a restricted RFC 9457-style response, and an existing JSON error envelope can be modeled with different properties and discriminator.

```json
{
  "scenarios": {
    "validation": {
      "status": 422,
      "media_type": "application/problem+json",
      "discriminator": "type",
      "schema": {
        "type": "object",
        "properties": {
          "type": {"type": "string"},
          "status": {"type": "integer"},
          "detail": {"type": "string"}
        },
        "required": ["type", "status"],
        "additionalProperties": false
      }
    }
  }
}
```

A schema supports the JSON Schema keywords `type`, `properties`, `required`, `additionalProperties`, `items`, `enum` and `const`. Each schema requires exactly one supported type. Unsupported keywords fail policy loading. A discriminator uses dot-separated property names. Every identifier and schema property must use letters, digits, dot, underscore or hyphen. The response body's optional `status` must match its actual HTTP status. Evidence contains parsed JSON, never raw response strings in diagnostic output.

```json
{"revision":"<full-candidate-commit>","results":[{"scenario":"validation","status":422,"media_type":"application/problem+json","body":{"type":"invalid","status":422}}]}
```

Run `lint-gate http-contract --root . --base "$BASE_SHA" --candidate "$CANDIDATE_SHA" --evidence response-evidence.json`. The result lists exercised scenarios and field-level failures. Exit 0 means the contract passed, exit 1 means a response violated it, and exit 2 means validation was incomplete. A missing or duplicated scenario, malformed evidence or mismatched revision is incomplete.

## Shared adapter contracts

The file `.lint-gate/adapter-contract.json` declares one port, a unique adapter inventory and expected JSON outcomes for every scenario. The producer invokes each implementation through its public interface. Error identities can be encoded in the expected JSON outcome.

```json
{"port":"storage","adapters":["memory","sqlite"],"scenarios":{"save-read":"value","missing":null,"repeated-save":"duplicate"}}
```

```json
{"revision":"<full-candidate-commit>","results":[{"adapter":"memory","scenario":"save-read","outcome":"value"}]}
```

Evidence must include exactly one non-skipped result for every adapter and scenario. Unexpected, missing, duplicated or skipped entries produce an incomplete result. A differing outcome fails and identifies its adapter and scenario. Add adapters and contract changes to the reviewed base policy with the corresponding consumer tests.

Run `lint-gate adapter-contract --root . --base "$BASE_SHA" --candidate "$CANDIDATE_SHA" --evidence adapter-evidence.json`. Exit codes match the HTTP check.

## CI and a working producer

In a protected PR workflow check out the current merge commit with full history, install the pinned released CLI, run the consumer's integration tests against that checkout and capture `git rev-parse HEAD` as the evidence revision. Then invoke both commands with the PR base SHA and the checked-out merge SHA. The base must be an ancestor of the candidate. Keep policy, workflow and the trusted producer under maintainer control. Publish sanitized reports, and protect the evidence files if their response bodies can contain sensitive data.

For example, after a trusted setup step installs a reviewed `lint-gate` binary, a consumer can opt in with these steps in its PR job. `tests/produce-contract-evidence` represents its own test command and must write both evidence files with the supplied revision.

```yaml
- uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
  with:
    fetch-depth: 0
    persist-credentials: false
- name: Exercise consumer contracts
  env:
    BASE_SHA: ${{ github.event.pull_request.base.sha }}
    CANDIDATE_SHA: ${{ github.sha }}
  run: |
    test "$(git rev-parse HEAD)" = "$CANDIDATE_SHA"
    tests/produce-contract-evidence "$CANDIDATE_SHA"
    lint-gate http-contract --base "$BASE_SHA" --candidate "$CANDIDATE_SHA" --evidence response-evidence.json
    lint-gate adapter-contract --base "$BASE_SHA" --candidate "$CANDIDATE_SHA" --evidence adapter-evidence.json
```

The `tests/fixtures/contracts/produce.py` fixture starts a real local HTTP endpoint and runs the same save/read, missing-key and repeated-save cases against dictionary and SQLite adapters. It writes one evidence file per check. The packaged CLI integration test exercises the fixture and a deliberately broken overwrite implementation.
