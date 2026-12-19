#[allow(dead_code)]
mod common;

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = r#"using Flag = bool;
struct Decoder {
    Decoder(bool a, bool b = false) {}
    int call(bool, const bool flag, bool other = false) { return flag || other; }
    int call(int value, bool flag) { return value + flag; }
    void refs(bool* p, bool& r, bool arr[2], bool v, const bool named) {}
    int declaration(bool a, bool b, bool c);
    template<class T> void templ(T value, bool a, bool b) {}
    void aliases(Flag a, Flag b, bool& c, bool (Flag)) {}
    void unnamed(bool, bool = false) {}
};
int outer(bool a, bool b) {
    auto callback = [](bool x, bool y) { return x && y; };
    return callback(a, b);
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
fn counts_direct_boolean_values_in_each_definition() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("decoder.cpp"), SOURCE).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{},"boolean_parameter_limits":{"cpp":1}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    let findings = report["findings"].as_array().unwrap();
    let values = findings
        .iter()
        .map(|f| {
            assert_eq!(f["rule"], "boolean-parameter-count");
            assert_eq!(f["status"], "reported");
            (
                f["range"]["start"]["line"].as_u64().unwrap(),
                f["score"].as_u64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [(3, 2), (4, 3), (6, 2), (8, 2), (10, 2), (12, 2), (13, 2)]
    );
}

#[test]
fn limit_severity_and_total_parameter_count_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("decoder.cpp"), SOURCE).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{},"boolean_parameter_limits":{"cpp":2},"severities":{"boolean-parameter-count":"error"}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["score"], 3);
    policy(
        root,
        json!({"mode":"strict","limits":{},"boolean_parameter_limits":{"cpp":3},"parameter_limits":{"cpp":4}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    assert_eq!(report["findings"].as_array().unwrap().len(), 1);
    assert_eq!(report["findings"][0]["rule"], "parameter-count");
    assert_eq!(report["findings"][0]["score"], 5);
    for limits in [json!({"cpp":0}), json!({"rust":1})] {
        policy(
            root,
            json!({"mode":"strict","limits":{},"boolean_parameter_limits":limits}),
        );
        assert_eq!(run(root, &["scan"]).0, 2);
    }
}

#[test]
fn baseline_and_comparison_preserve_signature_identity() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    policy(
        &base,
        json!({"mode":"baseline","limits":{},"boolean_parameter_limits":{"cpp":1},"severities":{"boolean-parameter-count":"error"}}),
    );
    fs::write(
        base.join("decoder.cpp"),
        "void configure(bool a, bool b) {}\n",
    )
    .unwrap();
    let (status, baseline) = run(&base, &["baseline"]);
    assert_eq!(status, 0, "{baseline}");
    assert_eq!(baseline["entries"].as_array().unwrap().len(), 1);
    assert_eq!(baseline["entries"][0]["rule"], "boolean-parameter-count");
    fs::write(
        base.join(".lint-action-baseline.json"),
        baseline.to_string(),
    )
    .unwrap();
    fs::write(
        candidate.join("decoder.cpp"),
        "\nvoid configure(bool a, bool b) {}\n",
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 0, "{report}");
    assert_eq!(report["comparison"]["unchanged"], 1);
    fs::write(
        candidate.join("decoder.cpp"),
        "void configure(bool a, bool b, bool c) {}\n",
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 1, "{report}");
    let changes = report["comparison"]["changes"].as_array().unwrap();
    assert!(
        changes
            .iter()
            .any(|change| change["category"] == "new" && change["current"]["score"] == 3),
        "{report}"
    );
}
