# Architecture checks

Set `architecture` in `.lint-gate/policy.json` to run dependency-cruiser 17.3.8 on repository-relative source roots. The bundled engine package also pins TypeScript 5.9.3. Existing scans without this section do not require Node.

```json
{
  "mode": "strict",
  "allow_empty": true,
  "architecture": {
    "roots": ["src"],
    "rules": {
      "forbidden": [
        {
          "name": "provider-boundary",
          "severity": "error",
          "from": { "pathNot": "^src/providers/" },
          "to": { "path": "^src/providers/sdk/" }
        }
      ]
    },
    "options": {
      "exclude": "node_modules",
      "tsConfig": { "fileName": "tsconfig.json" }
    }
  }
}
```

`rules` contains dependency-cruiser's native `forbidden`, `allowed` and `required` arrays. `options` accepts `exclude`, `doNotFollow`, `moduleSystems`, `tsConfig`, and `tsPreCompilationDeps`. Type-only imports are included by default. See the [dependency-cruiser rules reference](https://github.com/sverweij/dependency-cruiser/blob/v17.3.8/doc/rules-reference.md) for rule semantics. Place aliases in the selected TypeScript configuration. The engine reads candidate manifests and TypeScript resolution files as data. It does not execute a repository-owned dependency-cruiser configuration module.

Install the engine using Node 20.12, 22 or 24 and the provider's lockfile. The tool installation must be trusted independently of the scanned repository. Provide the absolute engine executable path as `LINT_GATE_DEPCRUISE`, or put that pinned executable on `PATH`. The tool checks the reported version, strips credentials from the child environment, restricts configured roots to the repository, and limits output and runtime. Install the candidate's dependencies separately when module resolution needs them. Unresolved edges, missing roots, invalid engine output, unavailable tooling, and graph limits produce an incomplete result. Dependency-cruiser warning and info rules are reported, and error rules block in strict and baseline modes. Architecture findings have no baseline waivers.

For the composite Action, opt in with `architecture: 'true'`. For the reusable `source-complexity.yml` workflow, set `architecture: true` under `with`. These options install the provider's locked engine with lifecycle scripts disabled. The ordinary scan reads rules from the trusted PR base policy and annotates the importer file without inventing line numbers. Pull request comparisons remain unavailable when architecture is enabled because file-level graph findings are not paired by the source comparison. GitHub App advisory summaries accept the report. Conversation publishing uses file-level review threads for blocking architecture findings in changed files when GitHub accepts them, and falls back to the maintained summary comment otherwise.

For a JavaScript-only repository, `allow_empty: true` permits the independent tree-sitter source selection to be empty while the architecture graph runs. Each architecture root still has to resolve to an existing path within the repository.
