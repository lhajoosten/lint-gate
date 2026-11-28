#[allow(dead_code)]
mod common;
use std::{fs, process::Command};

#[test]
fn timing_preserves_report_and_exit_for_success_blocking_and_diagnostics() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let timing_dir = tempfile::tempdir().unwrap();
    let config = root.join("policy.json");
    let source = root.join("file.rs");
    fs::write(
        &config,
        r#"{"mode":"strict","limits":{"rust":1},"duplication":{"minimum_tokens":10}}"#,
    )
    .unwrap();
    for (code, expected) in [
        ("fn a() {}", 0),
        ("fn a(x: bool) { if x {} }", 1),
        ("fn a( {", 2),
    ] {
        fs::write(&source, code).unwrap();
        let run = |timing: Option<&std::path::Path>| {
            let mut cmd = Command::new(common::binary());
            cmd.args(["scan", "--root"])
                .arg(root)
                .arg("--config")
                .arg(&config)
                .env_remove("LINT_GATE_TIMING_FILE");
            if let Some(path) = timing {
                cmd.env("LINT_GATE_TIMING_FILE", path);
            }
            cmd.output().unwrap()
        };
        let plain = run(None);
        let artifact = timing_dir.path().join("timing.json");
        let measured = run(Some(&artifact));
        assert_eq!(plain.status.code(), Some(expected));
        assert_eq!(plain.status.code(), measured.status.code());
        assert_eq!(plain.stdout, measured.stdout);
        assert_eq!(plain.stderr, measured.stderr);
        let timing: serde_json::Value =
            serde_json::from_slice(&fs::read(artifact).unwrap()).unwrap();
        assert!(timing["total_ns"].as_u64().is_some());
        assert!(timing["stages_ns"]["parsing"].as_u64().is_some());
        let failed_write = run(Some(&root.join("missing").join("timing.json")));
        assert_eq!(plain.status.code(), failed_write.status.code());
        assert_eq!(plain.stdout, failed_write.stdout);
        assert_eq!(plain.stderr, failed_write.stderr);
    }
}
