use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn git(root: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

fn commit(root: &Path, message: &str) -> String {
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", message]);
    git(root, &["rev-parse", "HEAD"])
}

struct Fixture {
    repo: tempfile::TempDir,
    base: String,
    head: String,
    merge: String,
}

impl Fixture {
    fn new(mode: &str, original: &str, proposed: &str) -> Self {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.name", "Fixture"]);
        git(root, &["config", "user.email", "fixture@example.invalid"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        fs::create_dir(root.join(".lint-gate")).unwrap();
        let policy = root.join(".lint-gate/policy.json");
        fs::write(
            &policy,
            serde_json::json!({"mode": mode, "limits": {"rust": 1}}).to_string(),
        )
        .unwrap();
        fs::write(root.join("sample.rs"), original).unwrap();
        let base = commit(root, "base");
        git(root, &["checkout", "-qb", "topic"]);
        fs::write(&policy, r#"{"mode":"report-only","limits":{"rust":99}}"#).unwrap();
        fs::write(root.join(".lint-gate/baseline.json"), "invalid").unwrap();
        fs::write(root.join("sample.rs"), proposed).unwrap();
        let head = commit(root, "candidate");
        git(root, &["checkout", "-q", "main"]);
        git(root, &["merge", "--no-ff", "-qm", "merge", "topic"]);
        let merge = git(root, &["rev-parse", "HEAD"]);
        Self {
            repo,
            base,
            head,
            merge,
        }
    }

    fn scan(&self, base: &str, head: &str, candidate: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_lint-gate"))
            .current_dir(self.repo.path())
            .args([
                "source-scan",
                "--base",
                base,
                "--head",
                head,
                "--candidate",
                candidate,
            ])
            .output()
            .unwrap()
    }
}

const CLEAN: &str = "fn sample() {}";
const VIOLATION: &str = "fn sample() { if true {} }";

#[test]
fn source_uses_base_policy_and_committed_bytes_in_both_modes() {
    for (mode, code, disposition) in [("strict", 1, "blocking"), ("report-only", 0, "reported")] {
        let fixture = Fixture::new(mode, CLEAN, VIOLATION);
        fs::write(fixture.repo.path().join("sample.rs"), CLEAN).unwrap();
        let result = fixture.scan(&fixture.base, &fixture.head, &fixture.merge);
        assert_eq!(result.status.code(), Some(code), "{:?}", result.stderr);
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["mode"], mode);
        assert_eq!(report["findings"].as_array().unwrap().len(), 1);
        assert_eq!(report["findings"][0]["rule"], "cyclomatic-complexity");
        assert_eq!(report["findings"][0]["status"], disposition);
        assert_eq!(report["comparison"]["changes"][0]["category"], "new");
        assert_eq!(report["comparison"]["candidate_revision"], fixture.merge);
    }
}

#[test]
fn clean_candidate_records_a_fix() {
    let fixture = Fixture::new("strict", VIOLATION, CLEAN);
    let result = fixture.scan(&fixture.base, &fixture.head, &fixture.merge);
    assert!(result.status.success());
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["findings"], serde_json::json!([]));
    assert_eq!(report["comparison"]["changes"][0]["category"], "fixed");
}

#[test]
fn missing_reversed_or_forged_merge_is_never_a_pass() {
    let f = Fixture::new("report-only", CLEAN, VIOLATION);
    let wrong_tree = git(f.repo.path(), &["rev-parse", &format!("{}^{{tree}}", f.base)]);
    let forged = git(
        f.repo.path(),
        &["commit-tree", &wrong_tree, "-p", &f.base, "-p", &f.head, "-m", "forged"],
    );
    for result in [
        f.scan(&f.base, &f.head, &forged),
        f.scan(&f.head, &f.base, &f.merge),
        f.scan(&f.base, &f.head, &f.head),
        f.scan(&"0".repeat(40), &f.head, &f.merge),
        f.scan("main", &f.head, &f.merge),
    ] {
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn incomplete_base_fails_even_when_report_only_candidate_is_clean() {
    let f = Fixture::new("report-only", "fn broken( {", CLEAN);
    let result = f.scan(&f.base, &f.head, &f.merge);
    assert_eq!(result.status.code(), Some(2));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["comparison"]["status"], "unavailable");
    assert_eq!(report["comparison"]["reason"], "base_analysis_failed");
}
