#[allow(dead_code)]
mod common;

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const SOURCE: &str = r#"#ifndef SAMPLE_HPP
#define SAMPLE_HPP
#define FEATURE 1
#define CHOOSE(x) ((x) ? 1 : 0)
#define RETURN_IF(x) do { \
    if (x) return; \
} while (false)
#define RETURN_VALUE return
#define TEXT "if (x) ? return : while"
#define CHARACTER '?'
#define RAW R"tag(if (x) ? return : while)tag"
#define COMMENT(x) ((x) /* if ? */ + 1)
#define REF(T) T&&
#define NUMBER(x) ((x) > 1'000 ? 1 : 0)
#define AFTER_COMMENT(x) ((x) /* ignored */ ? 1 : 0)
#define STRING_COMMENT "/* if ? */"
#if defined(ONE) && defined(TWO)
#define ENABLED 1
#endif
inline int f(int x) { return CHOOSE(x); }
#endif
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
fn detects_local_macro_control_flow_and_respects_severity() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("sample.hpp"), SOURCE).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{},"macro_control_flow":true}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    assert_eq!(report["diagnostics"], json!([]));
    assert_eq!(report["format_version"], 3);
    let findings = report["findings"].as_array().unwrap();
    let rows = findings
        .iter()
        .map(|f| {
            assert_eq!(f["rule"], "macro-control-flow");
            assert_eq!(f["severity"], "warn");
            assert_eq!(f["status"], "reported");
            assert!(f.get("score").is_none());
            (
                f["name"].as_str().unwrap(),
                f["range"]["start"]["line"].as_u64().unwrap(),
                f["construct"].as_str().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            ("CHOOSE", 4, "?"),
            ("RETURN_IF", 5, "do"),
            ("RETURN_VALUE", 8, "return"),
            ("NUMBER", 14, "?"),
            ("AFTER_COMMENT", 15, "?")
        ],
        "{report}"
    );
    policy(
        root,
        json!({"mode":"strict","limits":{},"macro_control_flow":true,"severities":{"macro-control-flow":"error"}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["status"] == "blocking")
    );
    policy(root, json!({"mode":"strict","limits":{"cpp":12}}));
    assert_eq!(run(root, &["scan"]).1["findings"], json!([]));
}

#[test]
fn macro_comparison_survives_line_shifts_and_reports_new_definitions() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    policy(
        &base,
        json!({"mode":"strict","limits":{},"macro_control_flow":true,"severities":{"macro-control-flow":"error"}}),
    );
    fs::write(base.join("sample.hpp"), "#define A(x) ((x) ? 1 : 0)\n").unwrap();
    fs::write(
        candidate.join("sample.hpp"),
        "// shifted\n#define A(x) ((x) ? 1 : 0)\n#define B(x) if (x) return\n",
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 1, "{report}");
    assert_eq!(report["comparison"]["unchanged"], 1);
    let changes = report["comparison"]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["category"], "new");
    assert_eq!(changes[0]["current"]["name"], "B");
}

#[test]
fn repeated_macro_names_are_ambiguous_and_error_macros_cannot_be_baselined() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    let source = "#if PLATFORM\n#define DECIDE(x) ((x) ? 1 : 0)\n#else\n#define DECIDE(x) if (x) return\n#endif\n";
    policy(
        &base,
        json!({"mode":"baseline","limits":{},"macro_control_flow":true,"severities":{"macro-control-flow":"error"}}),
    );
    fs::write(base.join("platform.hpp"), source).unwrap();
    fs::write(candidate.join("platform.hpp"), source).unwrap();
    let (status, baseline) = run(&base, &["baseline"]);
    assert_eq!(status, 0, "{baseline}");
    assert_eq!(baseline["entries"], json!([]));
    fs::write(
        base.join(".lint-action-baseline.json"),
        baseline.to_string(),
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 1, "{report}");
    let changes = report["comparison"]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 4);
    assert!(changes.iter().all(|c| c["match_status"] == "ambiguous"));
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["status"] == "blocking")
    );
}

#[test]
fn multiline_macro_tokens_do_not_end_the_directive() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"#define COMMENT(x) ((x) /* ignored
continued */ ? 1 : 0)
#define RAW(x) (R"tag(while
#define FAKE(x) if (x) return
return ?)tag"[0], (x) ? 1 : 0)
#define TEXT R"tag(if
return ?)tag"
#define ORDINARY 1
#define SPLIT(x)\
    ((x) /* ignored
continued */ ? 1 : 0)
#define LINE_COMMENT(x) (x) // skip \
    ? return
#define NEXT(x) ((x) ? 2 : 3)
int actual(bool a) { if (a) return 1; return 0; }
"#;
    fs::write(root.join("multiline.hpp"), source).unwrap();
    policy(
        root,
        json!({"mode":"strict","limits":{},"macro_control_flow":true}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    let findings = report["findings"].as_array().unwrap();
    let names = findings
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["COMMENT", "RAW", "SPLIT", "NEXT"], "{report}");
    assert!(findings.iter().all(|f| f["construct"] == "?"));
}

#[test]
fn repeated_macro_names_are_ambiguous_even_with_one_finding_per_side() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    policy(
        &base,
        json!({"mode":"strict","limits":{},"macro_control_flow":true,"severities":{"macro-control-flow":"error"}}),
    );
    fs::write(
        base.join("platform.hpp"),
        "#if PLATFORM\n#define DECIDE(x) ((x) ? 1 : 0)\n#else\n#define DECIDE(x) (x)\n#endif\n",
    )
    .unwrap();
    fs::write(
        candidate.join("platform.hpp"),
        "#if PLATFORM\n#define DECIDE(x) (x)\n#else\n#define DECIDE(x) ((x) ? 1 : 0)\n#endif\n",
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 1, "{report}");
    assert_eq!(report["comparison"]["unchanged"], 0);
    let changes = report["comparison"]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().all(|c| c["match_status"] == "ambiguous"));
}
