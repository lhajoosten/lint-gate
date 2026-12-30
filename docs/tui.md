# Review a saved check

Build locally with Rust 1.88 or newer. The default CLI and image omit the viewer and its terminal dependencies.

```sh
cargo build --locked --features tui
target/debug/lint-gate tui current.json
target/debug/lint-gate tui current.json --before previous.json --plain
```

Save stdout from `lint-gate check --explain` for the effective rules, architecture profiles, engine versions, scope and configuration digests. A normal check without the plan shows only the evidence it contains. Use `check --plan` to preview requirements. Supply regular check v1 JSON files of at most 8 MiB each. Final symlinks are rejected.

The checks tab shows the trusted source policy, runner digest, configuration paths and candidate policy changes when the report includes its plan. The viewer reserializes that plan to check its digest and compares engine file counts, scopes and configurations. It checks suite revisions and coverage totals. Coverage with no applicable changed lines is displayed as `not_applicable`.

The viewer reads local files. It never follows a finding to source, executes a tool, signs evidence or writes a report. It checks structure and verdict consistency but cannot authenticate saved JSON. Run the protected check for the authoritative verdict. The viewer returns 0 for a reported pass, 1 for blocking findings and 2 for incomplete evidence, previews, rejected input or I/O errors. The current report determines the outcome regardless of filters or prior results.

| Key | Action |
| --- | --- |
| Tab | Switch between observations and checks, including tests and effective policy |
| j, k or arrows | Move or scroll details |
| Home, End, PgUp, PgDn | Jump through entries or text |
| Enter, Esc | Open detail or return. Esc in the list resets filters |
| f, g | Cycle severity or order by engine job, severity or location |
| / | Search titles and evidence. Enter accepts and Esc clears |
| d | Cycle all, current only (+), prior only (-) and shared (=) |
| ?, q, Ctrl-C | Help, quit or interrupt even during search |

Comparison pairs identical displayed observations once per occurrence. Changing a location, diagnostic, dependency path or version can produce two entries. Check the revisions and scope on Tab before interpreting a missing finding as resolved.

At 96 columns the selected evidence appears beside the list. At smaller sizes press Enter. Below 40 columns or seven rows resize the terminal. Use `--plain` for screen readers or redirected output. On Unix, external SIGINT and SIGTERM request cleanup and exit 2. Plain output is automatic for a non-terminal stream or TERM=dumb. Control characters and directional overrides are escaped.

## Local verification

Run on Linux with Python 3.14 and the private directories from [native qualification](../benchmarks/native/qualification.md). Omit both fixture options for a standalone terminal test.

```sh
cargo test --locked
cargo test --locked --features tui
cargo build --locked --features tui
# The signed docs-only control requires pinned Ruff and OpenSSL.
python3.14 -IB tests/native/viewer.py target/debug/lint-gate
python3.14 -IB tests/native/tui.py --cli target/debug/lint-gate \
  --fixtures "$LAB/fixtures" --fixtures "$LAB/eslint-cases"
```

Use a local feature build only. Distribution of a viewer binary would require an additional review of its dependency notices. Keep the default distribution unchanged.
