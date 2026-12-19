#[allow(dead_code)]
mod common;

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = r#"int dispatch(int value, int flag) {
    switch (value) {
        case 0: if (flag && value) return 1; break;
        case 1: for (int i = 0; i < flag; ++i) { ++value; } break;
        case 2: return 3;
        default: break;
    }
    return value;
}
"#;

fn run(root: &Path, args: &[&str]) -> (i32, Value) {
    let output = Command::new(common::binary())
        .args(args)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}

fn policy(root: &Path, value: Value) {
    fs::write(root.join(".lint-action.json"), value.to_string()).unwrap();
}

#[test]
fn modified_and_classic_scores_are_independently_configurable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("dispatch.cpp"), SOURCE).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{"cpp":6},"modified_cyclomatic_limits":{"cpp":4}}),
    );
    let (status, report) = run(root, &["scan", "--explain"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0]["rule"], "cyclomatic-complexity");
    assert_eq!(findings[0]["score"], 7);
    assert_eq!(findings[1]["rule"], "modified-cyclomatic-complexity");
    assert_eq!(findings[1]["score"], 5);
    assert_eq!(findings[1]["range"]["start"]["line"], 1);
    policy(
        root,
        json!({"mode":"strict","limits":{},"modified_cyclomatic_limits":{"cpp":5}}),
    );
    assert_eq!(run(root, &["scan"]).0, 0);
    policy(root, json!({"mode":"strict","limits":{"cpp":6}}));
    assert_eq!(
        run(root, &["scan"]).1["findings"].as_array().unwrap().len(),
        1
    );
    policy(
        root,
        json!({"mode":"strict","limits":{},"modified_cyclomatic_limits":{"python":5}}),
    );
    assert_eq!(run(root, &["scan"]).0, 2);
}

#[test]
fn modified_switch_scores_compare_and_keep_separate_baselines() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    policy(
        &base,
        json!({"mode":"baseline","limits":{"cpp":1},"modified_cyclomatic_limits":{"cpp":1}}),
    );
    fs::write(base.join("dispatch.cpp"), SOURCE).unwrap();
    let (status, baseline) = run(&base, &["baseline"]);
    assert_eq!(status, 0, "{baseline}");
    let entries = baseline["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    fs::write(
        base.join(".lint-action-baseline.json"),
        baseline.to_string(),
    )
    .unwrap();
    fs::write(
        candidate.join("dispatch.cpp"),
        SOURCE.replace(
            "switch (value)",
            "while (flag > 0) { --flag; }\n    switch (value)",
        ),
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 1, "{report}");
    let changes = report["comparison"]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    for change in changes {
        assert_eq!(change["category"], "worsened");
        assert_eq!(change["match_status"], "matched");
        assert_eq!(
            change["current"]["score"].as_u64().unwrap(),
            change["previous"]["score"].as_u64().unwrap() + 1
        );
    }
}

#[test]
fn nested_switches_and_lambda_decisions_remain_separate() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"int choose(int a, int b) {
    auto callback = [](int x) { switch (x) { case 0: case 1: return 1; default: return 0; } };
    switch (a) {
        case 0: switch (b) { case 0: return 0; case 1: return 1; default: return 2; }
        default: return callback(b);
    }
}
"#;
    fs::write(root.join("nested.cpp"), source).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{},"modified_cyclomatic_limits":{"cpp":1},"severities":{"modified-cyclomatic-complexity":"warn"}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0]["score"], 3);
    assert_eq!(findings[1]["score"], 2);
    assert!(findings.iter().all(|f| f["status"] == "reported"));
}
