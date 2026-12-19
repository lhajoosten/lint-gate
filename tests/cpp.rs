#[allow(dead_code)]
mod common;

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const HEADER: &str = include_str!("fixtures/cpp/decoder.hpp");
const SOURCE: &str = include_str!("fixtures/cpp/decoder.cpp");

fn write_policy(root: &Path, policy: Value) {
    fs::write(root.join(".lint-action.json"), policy.to_string()).unwrap();
}

fn run(root: &Path, args: &[&str]) -> (i32, Value) {
    let output = Command::new(common::binary())
        .args(args)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.code().unwrap(), report)
}

#[test]
fn mixed_policy_scores_cpp_definitions_and_nested_callables() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("decoder.hpp"), HEADER).unwrap();
    fs::write(root.join("decoder.cpp"), SOURCE).unwrap();
    fs::write(
        root.join("script.py"),
        "def pass_through(x):\n    return x\n",
    )
    .unwrap();
    let policy = |complexity, nesting, parameters| {
        json!({"mode":"strict", "limits":{"cpp":complexity,"python":1},
            "nesting_limits":{"cpp":nesting}, "parameter_limits":{"cpp":parameters}})
    };
    write_policy(root, policy(6, 3, 2));
    assert_eq!(run(root, &["scan"]).0, 0);
    write_policy(root, policy(2, 1, 1));
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    assert_eq!(report["files_scanned"], 3);
    assert_eq!(report["diagnostics"], json!([]));
    let findings = report["findings"].as_array().unwrap();
    let scores = |line, path| {
        findings
            .iter()
            .filter(|item| item["path"] == path && item["range"]["start"]["line"] == line)
            .map(|item| {
                assert_eq!(item["language"], "cpp");
                assert_eq!(item["status"], "blocking");
                assert_eq!(item["severity"], "error");
                (
                    item["rule"].as_str().unwrap(),
                    item["score"].as_u64().unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        scores(4, "decoder.cpp"),
        [
            ("cyclomatic-complexity", 6),
            ("nesting-depth", 3),
            ("parameter-count", 2)
        ]
    );
    assert_eq!(
        scores(5, "decoder.cpp"),
        [
            ("cyclomatic-complexity", 3),
            ("nesting-depth", 2),
            ("parameter-count", 2)
        ]
    );
    assert_eq!(
        scores(20, "decoder.cpp"),
        [
            ("cyclomatic-complexity", 3),
            ("nesting-depth", 2),
            ("parameter-count", 2)
        ]
    );
    assert_eq!(
        scores(4, "decoder.hpp"),
        [
            ("cyclomatic-complexity", 3),
            ("nesting-depth", 2),
            ("parameter-count", 2)
        ]
    );
    assert_eq!(findings.len(), 12, "{report}");
}

#[test]
fn compares_overloads_across_line_shifts() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let candidate = dir.path().join("candidate");
    fs::create_dir(&base).unwrap();
    fs::create_dir(&candidate).unwrap();
    write_policy(&base, json!({"mode":"strict", "limits":{"cpp":1}}));
    fs::write(base.join("decoder.hpp"), HEADER).unwrap();
    fs::write(
        candidate.join("decoder.hpp"),
        format!(
            "// unrelated\n{}",
            HEADER.replace(
                "int process(int x) {
        return x ? 1 : 0;",
                "int process(int x) {
        return x && x ? 1 : 0;"
            )
        ),
    )
    .unwrap();
    let (status, report) = run(
        &candidate,
        &["compare", "--base-root", base.to_str().unwrap()],
    );
    assert_eq!(status, 1, "{report}");
    let comparison = &report["comparison"];
    assert_eq!(comparison["status"], "complete");
    assert_eq!(comparison["unchanged"], 3, "{report}");
    let changes = comparison["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{report}");
    let change = &changes[0];
    assert_eq!(change["category"], "worsened");
    assert_eq!(change["match_status"], "matched");
    assert_eq!(change["previous"]["scope"], change["current"]["scope"]);
    assert_eq!(change["previous"]["score"], 2);
    assert_eq!(change["current"]["score"], 3);
    assert_eq!(change["previous"]["range"]["start"]["line"], 18);
    assert_eq!(change["current"]["range"]["start"]["line"], 19);
    write_policy(&base, json!({"mode":"strict", "limits":{"cpp":3}}));
    assert_eq!(
        run(
            &candidate,
            &["compare", "--base-root", base.to_str().unwrap()]
        )
        .0,
        0
    );
}

#[test]
fn cpp_is_opt_in_and_invalid_selected_sources_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("valid.py"), "x = 1\n").unwrap();
    fs::write(root.join("broken.h"), "int broken( {\n").unwrap();
    write_policy(root, json!({"mode":"strict"}));
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    assert_eq!(report["files_scanned"], 1);
    write_policy(root, json!({"mode":"strict", "limits":{"cpp":12}}));
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 2, "{report}");
    assert_eq!(report["findings"], json!([]));
    assert_eq!(report["diagnostics"][0]["path"], "broken.h");
    assert_eq!(report["diagnostics"][0]["kind"], "parse_error");
    assert!(report["diagnostics"][0]["range"]["start"]["line"].is_number());
}

#[test]
fn cpp_parameter_and_nesting_rules_can_select_cpp_independently() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for extension in ["cpp", "cc", "cxx", "C", "hpp", "hh", "hxx", "h"] {
        fs::write(
            root.join(format!("source.{extension}")),
            "int f(int a, int b) { if (a) { if (b) return 1; } return 0; }\n",
        )
        .unwrap();
    }
    fs::write(root.join("source.c"), "not valid source").unwrap();
    write_policy(
        root,
        json!({"mode":"strict", "limits":{}, "nesting_limits":{"cpp":1}, "parameter_limits":{"cpp":1}, "severities":{"parameter-count":"warn"}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    assert_eq!(report["files_scanned"], 8);
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 16, "{report}");
    for pair in findings.chunks_exact(2) {
        assert_eq!(pair[0]["rule"], "nesting-depth");
        assert_eq!(pair[0]["status"], "blocking");
        assert_eq!(pair[1]["rule"], "parameter-count");
        assert_eq!(pair[1]["status"], "reported");
        assert_eq!(pair[0]["score"], 2);
        assert_eq!(pair[1]["score"], 2);
    }
}

#[test]
fn declarator_edges_and_try_blocks_are_scored_as_definitions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"struct A {
    int n;
    A(int x, int y) try : n(x) { if (y) ++n; } catch (...) { if (x) throw; }
    A() = delete;
    operator int() const { return n; }
};
int (*factory(int x, int y))(int, int, int) { return nullptr; }
int __fastcall callback(int (*cb)(int), int (&arr)[3], ...) { return cb(arr[0]); }
int __vectorcall choice(int x, int y = 0) { if (x and y) return 1; else if (x) return 2; else return 0; }
template <typename... T> void pack(int x, T... args) {}
void no_args(void) { auto lambda = [] { return 0; }; }
void declared(int a, int b, int c);
int seh(int a) { __try { if (a) return 1; } __except (1) { return 0; } return 0; }
template <typename... T> bool all(T... values) { return (... && values); }
"#;
    fs::write(root.join("edge.cpp"), source).unwrap();
    write_policy(
        root,
        json!({"mode":"strict", "limits":{"cpp":1}, "nesting_limits":{"cpp":1}, "parameter_limits":{"cpp":1}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    let scores = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["range"]["start"]["line"].as_u64().unwrap(),
                item["rule"].as_str().unwrap(),
                item["score"].as_u64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        scores,
        [
            (3, "cyclomatic-complexity", 4),
            (3, "nesting-depth", 2),
            (3, "parameter-count", 2),
            (7, "parameter-count", 2),
            (8, "parameter-count", 2),
            (9, "cyclomatic-complexity", 4),
            (9, "parameter-count", 2),
            (10, "parameter-count", 2),
            (13, "cyclomatic-complexity", 3),
            (13, "nesting-depth", 2),
            (14, "cyclomatic-complexity", 2),
        ],
        "{report}"
    );
}

#[test]
fn cpp_baselines_keep_distinct_overloads_and_reopened_namespaces() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = "namespace media { int f(int x) { return x ? 1 : 0; } }\nnamespace media { int f(double x) { return x ? 1 : 0; } }\n";
    write_policy(root, json!({"mode":"baseline", "limits":{"cpp":1}}));
    fs::write(root.join("overloads.h"), source).unwrap();
    let (status, baseline) = run(root, &["baseline"]);
    assert_eq!(status, 0, "{baseline}");
    let entries = baseline["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_ne!(
        entries[0]["identity"]["scope"],
        entries[1]["identity"]["scope"]
    );
    fs::write(
        root.join(".lint-action-baseline.json"),
        baseline.to_string(),
    )
    .unwrap();
    fs::write(
        root.join("overloads.h"),
        format!(
            "// shifted\n{}",
            source.replace("int f(int x)", "int f(\n int /* comment */ x)")
        ),
    )
    .unwrap();
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .all(|finding| finding["status"] == "baselined")
    );
}

#[test]
fn unexpanded_windows_calling_convention_macros_report_parse_errors() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_policy(root, json!({"mode":"strict", "limits":{"cpp":1}}));
    fs::write(
        root.join("callback.cpp"),
        "int WINAPI callback(int x) { if (x) return 1; return 0; }\n",
    )
    .unwrap();
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 2, "{report}");
    assert_eq!(report["diagnostics"][0]["kind"], "parse_error");
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("without macro expansion")
    );
    assert_eq!(report["findings"], json!([]));
}

#[test]
fn conditional_definitions_with_repeated_identity_cannot_share_a_waiver() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = "#ifdef WINDOWS\nint f(int x) { return x ? 1 : 0; }\n#else\nint f(int x) { if (x) return 1; return 0; }\n#endif\n";
    write_policy(root, json!({"mode":"baseline", "limits":{"cpp":1}}));
    fs::write(root.join("platform.cpp"), source).unwrap();
    let (status, baseline) = run(root, &["baseline"]);
    assert_eq!(status, 0, "{baseline}");
    assert_eq!(baseline["entries"], json!([]));
    fs::write(
        root.join(".lint-action-baseline.json"),
        baseline.to_string(),
    )
    .unwrap();
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .all(|finding| finding["status"] == "blocking")
    );
}

#[test]
fn cpp_callable_lines_exclude_nested_lambda_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source =
        "int outer() {\n auto f = [] {\n  int x = 1;\n  x++;\n  return x;\n };\n return f();\n}\n";
    fs::write(root.join("inline.hpp"), source).unwrap();
    write_policy(
        root,
        json!({"mode":"strict", "limits":{}, "callable_line_limits":{"cpp":3}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 0, "{report}");
    write_policy(
        root,
        json!({"mode":"strict", "limits":{}, "callable_line_limits":{"cpp":2}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{report}");
    assert_eq!(findings[0]["score"], 3);
    assert_eq!(findings[1]["score"], 3);
}

#[test]
fn lambda_capture_decisions_belong_to_enclosing_callable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"inline int run(bool a, bool b) {
    if (b) {
        auto callback = [value = a ? 1 : 0] { return value; };
        return callback();
    }
    return 0;
}
"#;
    fs::write(root.join("capture.hpp"), source).unwrap();
    write_policy(
        root,
        json!({"mode":"strict", "limits":{"cpp":2}, "nesting_limits":{"cpp":1}}),
    );
    let (status, report) = run(root, &["scan", "--explain"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{report}");
    assert_eq!(findings[0]["rule"], "cyclomatic-complexity");
    assert_eq!(findings[0]["score"], 3);
    assert_eq!(findings[1]["rule"], "nesting-depth");
    assert_eq!(findings[1]["score"], 2);
    for finding in findings {
        assert_eq!(finding["range"]["start"]["line"], 1);
    }
    write_policy(
        root,
        json!({"mode":"strict", "limits":{"cpp":3}, "nesting_limits":{"cpp":2}}),
    );
    assert_eq!(run(root, &["scan"]).0, 0);
}

#[test]
fn lambda_captures_and_bodies_keep_separate_owners() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"bool flag;
auto global = [value = flag ? 1 : 0] { return value; };
int outer(bool a, bool b) {
    auto callback = [value = a ? 1 : 0](bool input) { return input ? value : 0; };
    return callback(b);
}
int nested(bool a, bool b) {
    auto outer = [callback = [value = a ? 1 : 0](bool input) { return input ? value : 0; }](bool input) {
        if (input) return callback(input);
        return 0;
    };
    return outer(b);
}
"#;
    fs::write(root.join("captures.cpp"), source).unwrap();
    write_policy(root, json!({"mode":"strict", "limits":{"cpp":1}}));
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    let scores = findings
        .iter()
        .map(|f| {
            (
                f["range"]["start"]["line"].as_u64().unwrap(),
                f["scope"].as_array().unwrap().len(),
                f["score"].as_u64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        scores,
        [(3, 1, 2), (4, 2, 2), (7, 1, 2), (8, 2, 2), (8, 2, 2)],
        "{report}"
    );
}

#[test]
fn windows_member_calling_conventions_keep_definitions_and_declarations_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"using DWORD = unsigned long;
struct Decoder {
    static DWORD __stdcall callback(int value);
    int __stdcall process(int a, int b) { if (a) { if (b) return a; } return 0; }
    virtual int __cdecl query(int value) = 0;
    static int __fastcall fast(int a, int b) { return a ? b : 0; }
    int __vectorcall vector_decl(int value);
    int __vectorcall vector(int a, int b) const { return a ? b : 0; }
    int __thiscall member(int a, int b) { return a ? b : 0; }
    const char* text = "__stdcall";
};
"#;
    fs::write(root.join("decoder.hpp"), source).unwrap();
    write_policy(
        root,
        json!({"mode":"strict", "limits":{"cpp":1}, "nesting_limits":{"cpp":1}, "parameter_limits":{"cpp":1}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    assert_eq!(report["diagnostics"], json!([]));
    let findings = report["findings"].as_array().unwrap();
    let scores = findings
        .iter()
        .map(|f| {
            (
                f["range"]["start"]["line"].as_u64().unwrap(),
                f["rule"].as_str().unwrap(),
                f["score"].as_u64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        scores,
        [
            (4, "cyclomatic-complexity", 3),
            (4, "nesting-depth", 2),
            (4, "parameter-count", 2),
            (6, "cyclomatic-complexity", 2),
            (6, "parameter-count", 2),
            (8, "cyclomatic-complexity", 2),
            (8, "parameter-count", 2),
            (9, "cyclomatic-complexity", 2),
            (9, "parameter-count", 2)
        ],
        "{report}"
    );
    assert_eq!(findings[0]["range"]["start"]["column"], 5);
    assert_eq!(
        findings[0]["range"]["end"]["column"],
        source.lines().nth(3).unwrap().len() + 1
    );
    assert_eq!(findings[0]["scope"][0]["name"], "Decoder");
    write_policy(
        root,
        json!({"mode":"strict", "limits":{"cpp":3}, "nesting_limits":{"cpp":2}, "parameter_limits":{"cpp":2}}),
    );
    assert_eq!(run(root, &["scan"]).0, 0);
    fs::write(
        root.join("decoder.hpp"),
        format!("{source}\nint broken( {{\n"),
    )
    .unwrap();
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 2, "{report}");
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["kind"] == "parse_error"
                && d["range"]["start"]["line"].as_u64().unwrap() >= 12)
    );
}

#[test]
fn multiline_lambda_capture_lines_belong_to_enclosing_body() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"inline int run(bool a) {
    auto callback = [
        value = a ? 1 : 0
    ] {
        return value;
    };
    return callback();
}
"#;
    fs::write(root.join("capture.hpp"), source).unwrap();
    write_policy(
        root,
        json!({"mode":"strict", "limits":{}, "callable_line_limits":{"cpp":4}}),
    );
    let (status, report) = run(root, &["scan"]);
    assert_eq!(status, 1, "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{report}");
    assert_eq!(findings[0]["score"], 5);
    assert_eq!(findings[0]["range"]["start"]["line"], 1);
}
