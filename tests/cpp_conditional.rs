#[allow(dead_code)]
mod common;

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = r#"#if defined(A) && defined(B)
#endif
int choose(bool a, bool b, bool c) {
    if ((a && b) || (c ? a : b)) return 1;
    auto callback = [v = a && b && c](bool x) { return x ? (v ? 1 : 0) : 0; };
    const char* text = "a && b || c ? d : e"; // if (a && b && c)
    return a ? (b ? 1 : 2) : callback(c);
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
fn conditional_scores_report_maximal_expressions_and_keep_nested_callables_separate() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("conditions.hpp"), SOURCE).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{},"conditional_expression_limits":{"cpp":2}}),
    );
    let (status, report) = run(root, &["scan", "--explain"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    let scores = findings
        .iter()
        .map(|f| {
            (
                f["range"]["start"]["line"].as_u64().unwrap(),
                f["score"].as_u64().unwrap(),
                f["scope"].as_array().unwrap().len(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        scores,
        [(4, 4, 2), (5, 3, 2), (5, 3, 3), (7, 3, 2)],
        "{report}"
    );
    assert!(
        findings
            .iter()
            .all(|f| f["rule"] == "conditional-expression-complexity"
                && f["range"]["start"]["column"].as_u64().unwrap() > 1)
    );
    policy(
        root,
        json!({"mode":"strict","limits":{},"conditional_expression_limits":{"cpp":4}}),
    );
    assert_eq!(run(root, &["scan"]).0, 0);
    policy(root, json!({"mode":"strict","limits":{"cpp":20}}));
    assert_eq!(run(root, &["scan"]).0, 0);
}

#[test]
fn expression_baselines_survive_line_shifts_but_never_waive_changed_expressions() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    policy(
        &base,
        json!({"mode":"baseline","limits":{},"conditional_expression_limits":{"cpp":2}}),
    );
    fs::write(base.join("conditions.hpp"), SOURCE).unwrap();
    let (status, baseline) = run(&base, &["baseline"]);
    assert_eq!(status, 0, "{baseline}");
    assert_eq!(baseline["entries"].as_array().unwrap().len(), 4);
    fs::write(
        base.join(".lint-action-baseline.json"),
        baseline.to_string(),
    )
    .unwrap();
    fs::write(
        candidate.join("conditions.hpp"),
        format!("// shifted\n{SOURCE}"),
    )
    .unwrap();
    let args = ["compare", "--base-root", base.to_str().unwrap()];
    let (status, report) = run(&candidate, &args);
    assert_eq!(status, 0, "{report}");
    assert_eq!(report["comparison"]["unchanged"], 4);
    fs::write(
        candidate.join("conditions.hpp"),
        SOURCE.replace("a && b && c]", "a && b && c && a]"),
    )
    .unwrap();
    let (status, report) = run(&candidate, &args);
    assert_eq!(status, 1, "{report}");
    let changes = report["comparison"]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert!(
        changes
            .iter()
            .any(|change| change["category"] == "new" && change["current"]["score"] == 4)
    );
}
