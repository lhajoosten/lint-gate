//! Both the protected Source archive and the local Docker context use these paths.
use std::{fs, path::Path};

const NOTICES: [&str; 4] = [
    "LICENSE",
    "LICENSING.md",
    "NOTICE",
    "THIRD_PARTY_NOTICES.txt",
];

#[test]
fn image_uses_the_same_legal_notices_as_the_source_package() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let texts = root.join("src/distribution");
    let docker = fs::read_to_string(root.join("Dockerfile")).unwrap();
    // This exact instruction is the pinned publisher's compiler-stage replacement.
    assert_eq!(
        docker
            .matches("COPY --chmod=755 lint-gate /usr/local/bin/lint-gate")
            .count(),
        1
    );
    let inputs = NOTICES
        .map(|file| format!("src/distribution/{file}"))
        .join(" ");
    assert!(
        docker
            .lines()
            .any(|line| line == format!("COPY --chmod=644 {inputs} /usr/share/doc/lint-gate/"))
    );
    for file in &NOTICES[..3] {
        assert_eq!(
            fs::read(root.join(file)).unwrap(),
            fs::read(texts.join(file)).unwrap()
        );
    }
    let legal = fs::read_to_string(texts.join(NOTICES[3])).unwrap();
    for needle in [
        "ring 0.17.14 / LICENSE-BoringSSL",
        "tree-sitter 0.25.10 / LICENSE",
        "Copyright (c) 2018-2024 Max Brunsfeld",
        "Unicode-3.0",
        "BSD-3-Clause",
    ] {
        assert!(legal.contains(needle), "missing {needle}");
    }
}

#[cfg(unix)]
#[test]
fn offline_local_context_is_complete_and_cleanup_handles_partial_staging() {
    use std::process::Command;
    let temp = tempfile::tempdir().unwrap();
    let result = Command::new("bash")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "-euc",
            r#"
            source scripts/image-context.sh
            stage_lint_gate_image_context "$1/context" "$2"
            test "$("$1/context/lint-gate" --version)" = "lint-gate $3"
            for name in LICENSE LICENSING.md NOTICE THIRD_PARTY_NOTICES.txt; do
                cmp "src/distribution/$name" "$1/context/src/distribution/$name"
            done
            remove_lint_gate_image_context "$1/context"
            test ! -e "$1/context"
            mkdir -p "$1/partial/src/distribution"
            touch "$1/partial/src/distribution/LICENSE"
            remove_lint_gate_image_context "$1/partial"
            test ! -e "$1/partial"
            "#,
            "check-context",
        ])
        .arg(temp.path())
        .arg(env!("CARGO_BIN_EXE_lint-gate"))
        .arg(env!("CARGO_PKG_VERSION"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
