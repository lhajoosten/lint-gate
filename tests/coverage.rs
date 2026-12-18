use std::fs;
use std::path::Path;
use std::process::Command;

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}
fn run(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &str,
    trace: &Path,
) -> (i32, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .args(["coverage", "--root"])
        .arg(root)
        .args([
            "--base",
            base,
            "--candidate",
            candidate,
            "--evidence-revision",
            evidence,
            "--lcov",
        ])
        .arg(trace)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}
#[test]
fn coverage_uses_trusted_base_and_deduplicates_renamed_lines() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"strict","minimum":75,"include":["*.rs"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("old name.rs"),
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n",
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    let base = git(root, &["rev-parse", "HEAD"]);
    fs::rename(root.join("old name.rs"), root.join("new name.rs")).unwrap();
    fs::write(
        root.join("new name.rs"),
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\na\nb\nc\nd\n// comment\n",
    )
    .unwrap();
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"strict","minimum":0,"include":["*.rs"]}"#,
    )
    .unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "candidate"]);
    let candidate = git(root, &["rev-parse", "HEAD"]);
    let trace = root.join("trace.lcov");
    fs::write(&trace, "TN:a\nSF:new name.rs\nDA:9,1\nDA:10,1\nDA:11,1\nDA:12,0\nend_of_record\nTN:b\nSF:new name.rs\nDA:9,0\nDA:12,0\nend_of_record\n").unwrap();
    let (code, report) = run(root, &base, &candidate, &candidate, &trace);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["covered"], 3);
    assert_eq!(report["total"], 4);
    assert_eq!(report["minimum"], 75);
    assert_eq!(report["missed"][0]["line"], 12);
    let output = root.join("outputs");
    let summary = root.join("summary");
    let action = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .arg("github-coverage")
        .env("GITHUB_WORKSPACE", root)
        .env("RUNNER_TEMP", root)
        .env("GITHUB_OUTPUT", &output)
        .env("GITHUB_STEP_SUMMARY", &summary)
        .env("GITHUB_EVENT_NAME", "pull_request")
        .env("LINT_GATE_PR_BASE", &base)
        .env("LINT_GATE_COVERAGE_BASE", &base)
        .env("LINT_GATE_COVERAGE_CANDIDATE", &candidate)
        .env("LINT_GATE_COVERAGE_EVIDENCE_REVISION", &candidate)
        .env("LINT_GATE_COVERAGE_LCOV", &trace)
        .output()
        .unwrap();
    assert!(
        action.status.success(),
        "{}",
        String::from_utf8_lossy(&action.stderr)
    );
    assert!(String::from_utf8_lossy(&action.stdout).contains("file=new name.rs,line=12"));
    assert!(fs::read_to_string(summary).unwrap().contains("covered 3/4"));
    assert!(fs::read_to_string(output).unwrap().contains("report="));
    let (code, report) = run(root, &base, &base, &base, &trace);
    assert_eq!(code, 0);
    assert_eq!(report["status"], "not_applicable");
    git(root, &["checkout", "-q", &base]);
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"strict","minimum":80,"include":["*.rs"]}"#,
    )
    .unwrap();
    git(root, &["add", ".lint-gate-coverage.json"]);
    git(root, &["commit", "-qm", "80 percent"]);
    let strict_base = git(root, &["rev-parse", "HEAD"]);
    let tree = git(root, &["rev-parse", &format!("{candidate}^{{tree}}")]);
    let strict_candidate = git(
        root,
        &["commit-tree", &tree, "-p", &strict_base, "-m", "candidate"],
    );
    let (code, report) = run(
        root,
        &strict_base,
        &strict_candidate,
        &strict_candidate,
        &trace,
    );
    assert_eq!(code, 1, "{report}");
    assert_eq!(report["total"], 4);
    let (code, report) = run(root, &base, &candidate, &base, &trace);
    assert_eq!(code, 2);
    assert_eq!(report["status"], "incomplete");
    fs::write(&trace, "SF:other.rs\nDA:1,1\nend_of_record\n").unwrap();
    let (code, _) = run(root, &base, &candidate, &candidate, &trace);
    assert_eq!(code, 2);
}

#[test]
fn literal_git_paths_and_zero_instrumented_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"strict","minimum":100,"include":["*.rs"]}"#,
    )
    .unwrap();
    fs::write(root.join("- [x]: file.rs"), "hello\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    let base = git(root, &["rev-parse", "HEAD"]);
    fs::write(root.join("- [x]: file.rs"), "hello\n// comment\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "comment"]);
    let candidate = git(root, &["rev-parse", "HEAD"]);
    let trace = root.join("trace");
    fs::write(&trace, "SF:- [x]: file.rs\nDA:1,1\nend_of_record\n").unwrap();
    let (code, report) = run(root, &base, &candidate, &candidate, &trace);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["status"], "not_applicable");
    fs::remove_file(root.join("- [x]: file.rs")).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "delete"]);
    let deleted = git(root, &["rev-parse", "HEAD"]);
    fs::write(&trace, "").unwrap();
    let (code, report) = run(root, &candidate, &deleted, &deleted, &trace);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["status"], "not_applicable");
}

#[test]
fn configured_diff_context_does_not_count_unchanged_lines() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"strict","minimum":50,"include":["*.rs"]}"#,
    )
    .unwrap();
    fs::write(root.join("main.rs"), "old1\na\nb\nc\nold5\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    let base = git(root, &["rev-parse", "HEAD"]);
    fs::write(root.join("main.rs"), "new1\na\nb\nc\nnew5\n").unwrap();
    git(root, &["commit", "-qam", "candidate"]);
    let candidate = git(root, &["rev-parse", "HEAD"]);
    let trace = root.join("trace.lcov");
    fs::write(
        &trace,
        "SF:main.rs\nDA:1,0\nDA:2,1\nDA:3,1\nDA:4,1\nDA:5,0\nend_of_record\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .args(["coverage", "--root"])
        .arg(root)
        .args([
            "--base",
            &base,
            "--candidate",
            &candidate,
            "--evidence-revision",
            &candidate,
            "--lcov",
        ])
        .arg(trace)
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "diff.interHunkContext")
        .env("GIT_CONFIG_VALUE_0", "3")
        .env("GIT_DIFF_OPTS", "--unified=3")
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert_eq!(report["covered"], 0);
    assert_eq!(report["total"], 2);
}

#[test]
fn gate_combines_source_and_coverage_on_the_same_commits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    let commit = |src: &str| {
        fs::write(root.join("f.rs"), src).unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "fixture"]);
        git(root, &["rev-parse", "HEAD"])
    };
    fs::write(
        root.join(".lint-action.json"),
        r#"{"mode":"strict","limits":{"rust":1}}"#,
    )
    .unwrap();
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"strict","minimum":100,"include":["*.rs"]}"#,
    )
    .unwrap();
    let base = commit("fn old() {}\n");
    fs::write(root.join(".lint-action.json"), r#"{"mode":"report-only"}"#).unwrap();
    fs::write(
        root.join(".lint-gate-coverage.json"),
        r#"{"mode":"report-only","minimum":0,"include":["*.rs"]}"#,
    )
    .unwrap();
    let good = commit("fn good() {}\n");
    let bad = commit("fn bad(x: bool) { if x {} }\n");
    let bundle = tempfile::tempdir().unwrap();
    let trace = bundle.path().join("lcov.info");
    let gate = |candidate: &str, evidence: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lint-gate"));
        cmd.args(["gate", "--root"])
            .arg(root)
            .args([
                "--base",
                &base,
                "--candidate",
                candidate,
                "--evidence-revision",
                evidence,
                "--lcov",
            ])
            .arg(&trace);
        cmd
    };
    let check = |candidate: &str, evidence: &str, code: i32, status: &str| {
        let out = gate(candidate, evidence).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["gate"]["status"], status);
        report
    };
    check(&good, &good, 2, "incomplete");
    fs::write(&trace, "SF:f.rs\nDA:1,1\nend_of_record\n").unwrap();
    check(&good, &good, 0, "passed");
    let report = check(&bad, &bad, 1, "blocking");
    assert_eq!(report["gate"]["coverage"]["status"], "passed");
    assert_eq!(report["findings"][0]["rule"], "cyclomatic-complexity");
    check(&bad, &good, 2, "incomplete");
    fs::write(&trace, "SF:f.rs\nDA:1,0\nend_of_record\n").unwrap();
    let mismatch = gate(&good, &good)
        .arg("--github")
        .env("GITHUB_EVENT_NAME", "pull_request")
        .env("LINT_GATE_PR_BASE", &base)
        .env("GITHUB_SHA", &good)
        .env("RUNNER_TEMP", bundle.path())
        .output()
        .unwrap();
    assert_eq!(mismatch.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("clean checkout"));
    let report = check(&good, &good, 1, "blocking");
    assert_eq!(report["gate"]["source"], "passed");
    assert_eq!(report["gate"]["coverage"]["minimum"], 100);
    let summary = bundle.path().join("summary");
    let output = gate(&bad, &bad)
        .arg("--github")
        .env("GITHUB_EVENT_NAME", "pull_request")
        .env("LINT_GATE_PR_BASE", &base)
        .env("GITHUB_SHA", &bad)
        .env("RUNNER_TEMP", bundle.path())
        .env("GITHUB_STEP_SUMMARY", &summary)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let body = fs::read_to_string(summary).unwrap();
    assert!(body.contains("## Source checks") && !body.contains("## lint-gate quality gate"));
    assert!(
        body.contains("**violations**") && body.contains("covered 0/1"),
        "{body}"
    );
}
