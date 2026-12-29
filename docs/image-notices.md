# Image distribution notices

Both image producers install these read-only text files in `/usr/share/doc/lint-gate/` alongside the CLI in `/usr/local/bin/`.

| File | Content |
| --- | --- |
| `LICENSE` | Complete MIT License and copyright notice |
| `LICENSING.md` | Scope of the project grant and third-party terms |
| `NOTICE` | Attribution and existing third-party credits |
| `THIRD_PARTY_NOTICES.txt` | License and notice files from the locked Linux Rust dependency graph |

The [protected Source caller](../.source/workflows/rolling-release.ts) pins Rolling Release to `708f7d540a9614c2ec0f301c0422f4cb074b310d`. Its [publisher](https://source.tanstack.com/@lhajoosten/rolling-release/blob/708f7d540a9614c2ec0f301c0422f4cb074b310d/integrations/source/publish-image.mjs) archives `Dockerfile`, `src`, `Cargo.toml` and `Cargo.lock` from the exact landing. It adds a Rust compiler stage and replaces the executable copy instruction. The separate notice copy in the [Dockerfile](../Dockerfile) therefore uses [src/distribution](../src/distribution), which travels in that same immutable archive. The fallback [local build](../scripts/build-image.sh) stages only the executable and these four files. Its exit trap removes the files and directories even when staging fails.

## Offline verification

Run the following checks after changes to policy notices, dependencies or packaging. Use an existing Linux Cargo cache and Python 3.14. No registry access or Docker daemon is needed.

```sh
python3.14 -I scripts/distribution-notices.py
cargo test --locked --offline --test distribution
```

To refresh the mirrors after review, run `python3.14 -I scripts/distribution-notices.py --write`, inspect the diff and repeat the checks. The generator includes build dependencies and procedural macros, keeps upstream license alternatives, groups identical notices, and normalizes line endings and trailing spaces. The Tree-sitter 0.25.10 crate includes the Unicode license but omits the project MIT text. The [supplemental copy](../scripts/licenses/tree-sitter-0.25.10.txt) matches the [upstream tag](https://github.com/tree-sitter/tree-sitter/blob/v0.25.10/LICENSE). Check the new tag on upgrades. External linters are separately installed tools and do not ship in this image.

The [image smoke test](../scripts/test-image.sh) compares all four installed files with the reviewed inputs using read-only, network-disabled containers. Also verify the actual Rust runtime and base image notices for the chosen build toolchain and digest before distribution. The generated list covers Cargo dependencies for `x86_64-unknown-linux-gnu`. It does not inventory operating-system packages or resolve the separate [contribution question](../LICENSING.md).
