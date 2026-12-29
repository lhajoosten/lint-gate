# Native engine contracts

Use these contracts with [the local check protocol](lint-gate-2.md) and its [fixed collector](../scripts/collect-native.py). The verifier never installs a tool. A missing executable, unsupported version, timeout, unresolved required import, inconsistent report or unknown diagnostic leaves the check incomplete. Keep the existing required jobs until the complete environment has passed the same tests.

## Qualified inputs

The table gives the exact versions exercised on Linux x86-64. The runtime digest also needs to cover tool binaries, interpreters, installed packages, plugins, compiler components, immutable configuration and the collector. Version strings alone cannot establish provenance.

| Engine and upstream contract | Native interface and decision | Local evidence | Upstream license |
| --- | --- | --- | --- |
| [Ruff 0.17.7](https://docs.astral.sh/ruff/linter/) | `ruff check --output-format json`. Exit 0 means no diagnostics, 1 means diagnostics, 2 means execution failed. Disable fixes, cache, Git ignore discovery and force exclusions. | Real F401, healthy Python projects and negative parser tests | MIT |
| [ty 1.4.0](https://docs.astral.sh/ty/reference/exit-codes/) | `ty check --output-format sarif --error-on-warning --error import-not-found`. Require SARIF 2.1.0, one ty run, driver identity, rule declarations and one primary physical location. Expect 0 or 1 to agree with the results. | Real assignment errors, missing imports and a mixed failure. Resolution failure yields exit 2 in Lint Gate even when ty returned 1. | MIT |
| [Oxlint 1.98.0](https://oxc.rs/docs/guide/usage/linter/type-aware) | `oxlint --disable-nested-config --no-ignore --threads=2 --format json`. Require file count, nonempty rules, valid spans and matching exit status. Only a native error implies native exit 1. | Real unused variable and TS2322/TS2303. Use `type_aware: true` to run `--type-aware --type-check` in one process with tsrs 7.1.0-rc.5. | MIT, tsrs Apache-2.0 |
| [Clippy 0.1.101](https://doc.rust-lang.org/cargo/reference/external-tools.html) | `cargo clippy --workspace --all-targets --keep-going --message-format=json -- -D warnings`. Parse Cargo JSON Lines including artifacts, diagnostics and the final build status. | Real Clippy findings, clean workspace, failure with a skipped dependent and cold and warm runs | MIT OR Apache-2.0 |
| [Dependency Cruiser 18.9.1](https://github.com/sverweij/dependency-cruiser/blob/main/doc/output-format.md) | `depcruise --config <generated.json> --output-type json <mapped directories>`. This JSON reporter returned **0 even for broken rules**. Inspect the graph, per-edge rule flags, summary and advised exit code. | Real allowed, forbidden, type-only and circular imports, core leaves and unresolved targets | MIT, TypeScript 7.1.2 Apache-2.0 |
| [Import Linter 2.18](https://import-linter.readthedocs.io/en/latest/contract_types/forbidden/) | `lint-imports --no-logo --no-cache <trusted.toml>`. No supported JSON reporter in this version. Require a complete matching text report, 0 with all contracts kept or 1 with witnessed breaks. | Real Grimp 3.21 graph, named direct and transitive paths, protected callers, sibling cycles and broken-contract reports | BSD-2-Clause for both |
| [Cargo 1.101.0](https://doc.rust-lang.org/stable/cargo/commands/cargo-metadata.html) | `cargo metadata --offline --locked --format-version 1 --all-features`. Require exit 0 and a resolved workspace graph. | Real renamed dependencies, forbidden edges and a cycle through a dev dependency | MIT OR Apache-2.0 |

The [ESLint JSON formatter](https://eslint.org/docs/latest/use/formatters/) adapter targets ESLint 10.0.0 (MIT). Only its documented wire contract and failure cases have been tested here. **Pending binary qualification.** The offline tooling had no matching executable. It uses `eslint --no-config-lookup --no-ignore --no-inline-config --config <reviewed.mjs> --format json`. Require exactly one result per input, consistent warning and error totals, no fatal events, and status 0 or 1 consistent with the native errors. Keep the independent plugin check until the pinned plugin, parser and executable pass real golden cases. A missing ESLint installation was tested directly. It returned 2 during collection, then verification returned 2 for the absent evidence.

Node 26.15.1, CPython 3.14.11 and Rust 1.101.0 were used for qualification. External engines run separately and are absent from the CLI image. See [the image notice inventory](image-notices.md) for bundled components. Recheck upstream notices and the licenses for any extra packages or plugins when building a runner.

## One native policy per tool

The trusted plan contains the exact job list and mandatory tools. An empty or overlapping selection for a given engine is invalid. The scope includes every selected file, even when it did not change. The tool reads the complete committed tree. Inventorying the inputs makes the planned scope reviewable. Some engines only report files with findings, so the trusted broker must verify the exact invocation and byte-complete output. An empty array from an unauthenticated process proves nothing.

- For Ruff and ty, use a self-contained standalone TOML or the `pyproject.toml` directly under the job root with `[tool.ruff]` or `[tool.ty]`. The collector restores the protected project bytes in its disposable tree. Ruff uses an explicit config. ty uses `--project .` for the project file because `--config-file` accepts a standalone ty config. A competing `ty.toml` or Ruff `extend` is rejected. Include the same reviewed Python paths in ty as in Import Linter. Supply dependency paths through the immutable runtime. Path settings must resolve correctly from the job or config directory.
- For Oxlint, use audited self-contained JSON. The collector stages the protected file at the disposable job root because Oxlint resolves override globs from the config directory. External `extends` and `jsPlugins` are unsupported. Keep executable plugins in a separate trusted worker. Run the type-aware job where the project's TS config and dependency tree are available. Keep a separate compiler check if it covers additional project references or build products. Only request ESLint for extra coverage such as legacy plugins. Its config is executable, so require a reviewed standalone module resolving dependencies exclusively from the trusted runner. Never load a candidate plugin in a privileged process.
- For Clippy, select the entire workspace with `paths: ["."]` and omit `config`. Cargo reads the committed manifests and locked dependencies in a dedicated isolated worker. The collector drops alias-only Cargo config tables and rejects other Cargo config files. Changes to the toolchain, Clippy config, manifest `[lints]`, `[workspace.lints]`, package removal from a workspace root, package auto-discovery, build-script selection, explicit target declarations or local feature definitions require separate review. Changing an intermediate feature can remove code from a default build without changing a target or the default list itself. Lint Gate compares the feature names and their member sets, so reordering them is safe. Changes to ordinary dependency versions can be analyzed with fresh evidence. The schema covers default features on the runner target. It makes no claim about inactive conditional compilation, orphan files or every target triple. The file list bounds source locations. Target inventory is the evidence of workspace coverage.
- [Rust JSON diagnostics](https://doc.rust-lang.org/rustc/json.html) must have primary spans in scope. A compiler error code, missing target, unparseable event, failed dependency, unexpected stderr or absent final record is incomplete. A complete run with mapped lint errors can have Cargo status 101. Collect `cargo metadata --offline --locked --quiet --format-version 1 --no-deps` first and supply its raw output in the signed Clippy record. Compare workspace, package IDs, target names, kinds and paths to the actual observations. Account for all committed manifests under the declared root. Only a virtual root manifest can lack a corresponding package. Choose separate roots for independent workspaces. A candidate may not delete a manifest while retaining Rust sources under it. Preserve valid lint findings if another target could not run.
- Review tool-specific suppressions and native rule lists independently. A severity mapping applies to a reported rule. It cannot turn a native error into a warning, enable a disabled rule or guarantee the absence of suppressions. The worker must not sign its own output.

The primary location uses one-based UTF-8 byte columns and exclusive ends. Ruff and the pinned ty formatter use Unicode scalar columns. ESLint uses UTF-16 units. Oxlint and rustc supply byte offsets. The verifier checks the conversions against the committed file. Graph findings report the file or import line when the engine supplies one and the witnessed path in `dependency_path`. Python parser and dependency-resolution issues, TypeScript TS2307 and verified TypeScript project diagnostics are in `engines[].issues`. A separate type defect in that same run remains in `findings`. The process still returns 2.

## Type-aware TypeScript projects

Use `type_aware: true` for a protected Oxlint job with `tsconfig.json` at the declared root. The plan pins the complete tsrs build identity. The worker uses the same backend to [print the resolved configuration](https://www.typescriptlang.org/docs/handbook/compiler-options.html) with `tsrs --showConfig --project NAME` in both revisions. This reads native JSONC and inherited settings. Only the subsequent Oxlint invocation requests type checking.

The trusted root can name up to 16 unique sibling `tsconfig.NAME.json` projects in its references. The verifier checks the entire expected project list, options and non-file settings, including inherited changes in files with unrelated names. It permits ordinary file additions and deletions. Each selected file must belong to exactly one candidate project. JavaScript inputs require `checkJs`. Selected declaration files require library checking. A native file count can include inputs even when those settings leave their types unchecked. Missing inputs, changed options or references, `noCheck`, disabled analysis, deeper reference chains and competing nested project files are incomplete. Use separate jobs for independent roots. This qualification covers the declared project roots. Keep independent checks for build products and other targets.

A missing type library can produce a file-level `typescript(tsconfig-error)` diagnostic with an empty label list. Only a verified configuration filename is accepted for this diagnostic. The native explanation is preserved without inferring a line or column. A missing imported module is also incomplete. A separate TS2322 in the same run remains a located blocking finding.

## Evidence for type coverage

The effective plan marks ty and type-aware Oxlint jobs with `type_coverage` set to `required@1`. Recollect receipts when upgrading the collector. No additional compiler run is needed. A project can contain a selected input with no diagnostics because the checker did not check it.

- The collector forces ty's `import-not-found` rule and sets `analysis.respect-type-ignore-comments=false`. The latter keeps an ordinary `# type: ignore` from hiding an unresolved import. Ty merges exemption arrays, and a per-file override can take priority over a command-line error level. The verifier rejects a ty diagnostic baseline, nonempty `allowed-unresolved-imports` or `replace-imports-with-any`, and conflicting per-file settings. This does not change Lint Gate’s existing source baseline.
- A comment can still suppress the one import check needed to establish that Import Linter saw a resolved graph. The verifier detects blanket ty suppressions and those naming a missing-import rule. It leaves unrelated targeted ty suppressions to the native checker. For a required TypeScript check, file-level `@ts-nocheck` or a line directive `@ts-ignore` or `@ts-expect-error` can hide a missing import or a type error. A later leading `@ts-check` re-enables checking. The pinned backend recognizes a reason introduced by a colon after either file directive, and can recognize line suppressions in comments with more than three slashes. A job that intentionally tests suppressed type failures needs a separate reviewed scope.
- For possible directives the verifier examines Tree-sitter comment nodes in the committed source. Literal strings and ordinary prose do not count. The first detected gap per job appears in `engines[].coverage_gap` with ID `lint-gate/unverified-type-coverage`, path, one-based byte position and directive. No native tool is credited for that diagnosis. Other confirmed findings remain visible. Incomplete evidence returns 2.
- These checks target demonstrated omissions in the pinned engines. They do not prove complete module resolution in dynamic runtimes or disable every language or plugin suppression. Keep existing specialist checks until the relevant consumer has demonstrated parity.

## Native Python contracts

This declaration reuses one project's settings and avoids repeating every contract name. The package's parent is the job root for Import Linter. Both jobs select the same package.

```json
[
  {
    "id": "orders-imports",
    "engine": "import-linter",
    "root": "src",
    "paths": ["orders"],
    "config": "pyproject.toml"
  },
  {
    "id": "orders-types",
    "engine": "ty",
    "root": ".",
    "paths": ["src/orders"],
    "config": "pyproject.toml",
    "rules": [{"id": "invalid-assignment", "severity": "error"}]
  }
]
```

```toml
[tool.ty.environment]
python-version = "3.14"

[tool.importlinter]
root_package = "orders"
include_external_packages = true

[[tool.importlinter.contracts]]
name = "Respect layers"
type = "layers"
layers = ["orders.adapter", "orders.service", "orders.model"]

[[tool.importlinter.contracts]]
name = "Only adapters import OS"
type = "forbidden"
source_modules = ["orders.model", "orders.service"]
forbidden_modules = ["os"]
```

This example corresponds to the [real fixture](../tests/native/qualify.py). It catches an indirect import from the model through the service and adapter to `os`. Named jobs support one regular package with all its `.py` inputs, 1–128 named built-in contracts covering layers, forbidden imports and protected modules, plain dotted module names, `id`, `include_external_packages` and `allow_indirect_imports`. Each contract becomes a required error keyed by its ID or name. If a severity map is supplied it must match exactly. Unsupported options, custom classes, ambiguous names, namespace packages and stubs are rejected.

The native `protected` contract restricts direct callers of a module or package. For example, the following separate contract allows the model to load two private packages. An empty `allowed_importers` array allows no outside callers.

```toml
[[tool.importlinter.contracts]]
name = "Only model"
type = "protected"
protected_modules = ["orders.adapter", "orders.shared"]
allowed_importers = ["orders.model"]
```

A reported direct caller must be outside the protected package and the allowed importer subtrees. Each package and allowed caller must exist in the root. The pinned reporter writes `(l.1, 2)` for repeated protected imports but `(l.1, l.2)` for layers and forbidden contracts. Lint Gate preserves individual line locations and checks each against the original file. Protected paths cannot include invented transitive hops.

Every package directory, including intermediate parents with no direct source files, must have an `__init__.py`. Otherwise Grimp can omit the entire subtree. External nodes can inflate the native summary so a high reported file count does not prove complete analysis. The [Product Tree probe](../benchmarks/native/results/python_graph.json) records the observed gap. Keep custom plugin checks independent.

## What the profiles prove

- **TypeScript and JavaScript.** Dependency Cruiser checks all mapped files, including type-only dependencies. All selected files must occur in the reported graph. Each dependency must resolve to one of them or to a reported core leaf. A package that needs external npm resolution, custom aliases or unassigned files is outside the constrained profile. Keep the existing 17.3.8 integration and its native rules for those projects. Keep the versions separate on PATH. The original CLI and this candidate both returned 2 on a legacy policy pointed at the real 18.9.1 executable. Set `LINT_GATE_DEPCRUISE` to the trusted legacy binary when using an existing scanner architecture policy.
- **Python.** Import Linter checks forbidden direct imports and `acyclic_siblings` for the mapped package. Keep its top-level initializer empty or comment-only. It reports cycle-breaking edges. Do not infer a complete Python cycle path from a single suggested break. Ty supplies separate resolution coverage because Grimp may omit unresolved imports.
- **Rust.** Cargo metadata is authoritative for crate identity, renamed dependencies and the enabled feature graph. Lint Gate checks directed workspace edges including build and dev dependencies and returns a deterministic cycle witness. Each local manifest must be mapped, apart from a virtual workspace root. Cargo can reject a normal dependency cycle before producing a graph. That is incomplete analysis. There is no inferred Rust module graph.

For Rust module work, [cargo-modules](https://github.com/regexident/cargo-modules) offers a separate resolved graph and [archunit](https://docs.rs/archunit/latest/archunit/) offers project-level tests. [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) addresses dependency policy. None is needed for the workspace edge checks here. Qualify module paths, macros and conditional builds independently before claiming that level of coverage.
