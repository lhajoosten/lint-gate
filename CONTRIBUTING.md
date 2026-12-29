# Contributing to lint-gate

Read [the README](README.md) to choose between the local Rust scanner, native
Source and GitHub consumer paths. Use the Rust version required by
`Cargo.toml` and a C toolchain for the parsers. Run `cargo fmt --all -- --check`,
`cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`
for Rust changes. Exercise the affected CLI or adapter with a disposable fixture.

Changes to the report contract, trusted base policy and GitHub App publishing
need focused verification against the relevant [provider examples](docs/examples/README.md).
Describe the affected interface and observed results in the Source PR.
Follow the title convention in the README.
