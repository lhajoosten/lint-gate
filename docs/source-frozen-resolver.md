# Frozen dependencies for protected Source comparisons

Only a trusted Source runner should set these variables. This opt-in mode supports single-root pnpm production installs on Linux x86-64 glibc. The default scanner, GitHub, signed check and standalone paths keep their existing behavior. Dependency Cruiser 17.3.8 and TypeScript 5.9.3 come from the scanner's architecture-engine lockfile. Use an absolute LINT_GATE_DEPCRUISE path.

## Provision separately

Use a clean, credential-free worker with a reviewed offline package cache, pinned Node and pnpm binaries and a protected copy of this script. For each reviewed dependency set, export only the three named blobs from a full trusted Git revision into a separate directory. Review package sources, integrity hashes, workspace options and packageManager beforehand. Reject hooks, other package roots, local patches, local dependencies and implicit package manager downloads. Never install a candidate checkout or read its rc files.

```sh
set -eu
mkdir "$dir"
for name in package.json pnpm-lock.yaml pnpm-workspace.yaml
do
  git -C "$objects" --no-replace-objects show "$revision:$name" > "$dir/$name"
done
(cd "$dir" && pnpm install --prod --frozen-lockfile --offline --ignore-scripts --ignore-pnpmfile)
```

Run the packer once with one directory for each distinct input set. For the Rolling Release controls use 66b341a6ad985d6a614e4a2ab2d015a7d81c2a35, 6d843b45f413f0cfb57cdb96e22802636907e13e and 519f0808a7dae8fb040118ca8f287c6f7cf5e444, Node 26.15.0 and pnpm 12.31.0.

```sh
python3 -IB scripts/freeze-resolver.py "$new_store" "$first" "$second" "$third" > pins.json
```

Independently review and pin the emitted map outside the repository. Never accept the map alongside an untrusted cache or compute new approvals during PR verification. Store the snapshots as read-only artifacts, preserving internal symlinks. The key hashes the concatenated lowercase SHA-256 hex strings of the three files in the order above. Values hash sorted file and relative link records. Any input change requires a new reviewed pin, including a package-only change.

## Run the gate

Build from the approved immutable scanner commit using Rust 1.88.0 and `cargo build --locked --release`. Verify the provider commit, binary digest, Node and engine installation before use. Pass only an allowlisted environment, fresh private temporary directory and the independently obtained Source comparison IDs. No credential or executable from the PR is needed.

```sh
export LINT_GATE_NODE_STORE="$absolute_read_only_store"
export LINT_GATE_NODE_PINS="$(cat "$protected_pins")"
lint-gate source-scan --root "$objects" --base "$base" --head "$head"
```

For local reproduction with the above inputs, run `python3.14 -IB tests/native/resolver.py --cli target/release/lint-gate --repo "$objects"`. The object store must have the two base/head pairs. This uses a disposable clone for controls.

The gate independently selects and verifies a private copy for each side. It rejects committed node_modules, escaping links, missing pins and changed contents. Explicit base resolver options take precedence. Otherwise this mode enables Node ESM package exports with import, node and default conditions. Use only for reviewed ESM projects. Both first-party and installed edges are traversed. Existing restrictions and violations still apply.

## Native parser alternatives

The reviewed oxc-parser 0.165.1 N-API loader tries a local binary, then the optional installed platform package. Other OS, CPU and libc variants are conditional. WASI is a fallback when native loading fails or is explicitly requested. The trusted runtime uses the default native path without overrides. This check establishes static resolution only.

The scanner verifies the exact loader and GNU binary digests, the two resolved active imports, and the complete missing edge and leaf sets. The 82 probes comprise 28 local native binary paths plus 27 alternative packages and their manifests. To review the set, inspect the pinned loader and sort its unresolved specifiers by byte order, join with LF without a trailing LF, and compare SHA-256 to ALTERNATIVES in src/architecture/oxc.rs. An import of the same missing name from any other module fails. A changed loader, missing active binding, different probe set or unrelated unresolved import remains incomplete (2). A fully resolved forbidden edge still blocks (1).
