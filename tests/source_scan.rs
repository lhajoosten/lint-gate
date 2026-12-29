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
        if mode == "baseline" {
            fs::write(
                root.join(".lint-gate/baseline.json"),
                r#"{"scoring_version":1,"entries":[]}"#,
            )
            .unwrap();
        }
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
    let wrong_tree = git(
        f.repo.path(),
        &["rev-parse", &format!("{}^{{tree}}", f.base)],
    );
    let forged = git(
        f.repo.path(),
        &[
            "commit-tree",
            &wrong_tree,
            "-p",
            &f.base,
            "-p",
            &f.head,
            "-m",
            "forged",
        ],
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

#[test]
fn computed_source_merge_matches_the_combined_gate_source_report() {
    for mode in ["strict", "report-only", "baseline"] {
        let fixture = Fixture::new(mode, CLEAN, VIOLATION);
        let root = fixture.repo.path();
        let executable = env!("CARGO_BIN_EXE_lint-gate");
        let computed = || {
            Command::new(executable)
                .current_dir(root)
                .args([
                    "source-scan",
                    "--base",
                    &fixture.base,
                    "--head",
                    &fixture.head,
                ])
                .output()
                .unwrap()
        };
        let observed = computed();
        assert_eq!(
            observed.status.code(),
            Some(i32::from(mode != "report-only"))
        );
        assert_eq!(observed.stdout, computed().stdout);
        let mut source: Value = serde_json::from_slice(&observed.stdout).unwrap();
        let merge = source["comparison"]["candidate_revision"].as_str().unwrap();
        let tree = |revision: &str| git(root, &["rev-parse", &format!("{revision}^{{tree}}")]);
        assert_eq!(tree(merge), tree(&fixture.merge));

        let lcov = root.join("coverage.info");
        fs::write(&lcov, "SF:sample.rs\nDA:1,1\nend_of_record\n").unwrap();
        let combined = Command::new(executable)
            .current_dir(root)
            .args([
                "gate",
                "--base",
                &fixture.base,
                "--candidate",
                merge,
                "--evidence-revision",
                merge,
                "--lcov",
                lcov.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        let mut gate: Value = serde_json::from_slice(&combined.stdout).unwrap();
        assert_eq!(
            gate["gate"]["source"],
            if mode == "report-only" {
                "passed"
            } else {
                "blocking"
            }
        );
        gate.as_object_mut().unwrap().remove("gate");
        // The combined gate suppresses baseline advice when its coverage leg
        // fails. The policy output and classification are provider independent.
        source["comparison"]
            .as_object_mut()
            .unwrap()
            .remove("baseline_advice");
        gate["comparison"]
            .as_object_mut()
            .unwrap()
            .remove("baseline_advice");
        assert_eq!(source, gate);
    }
}

fn source_architecture(
    engine: &std::ffi::OsStr,
    before: &str,
    after: &str,
    severity: &str,
) -> (i32, Value) {
    let fixture = Fixture::new("strict", "fn f() {}", "fn g() {}");
    let root = fixture.repo.path();
    fs::create_dir(root.join("src")).unwrap();
    let config = serde_json::json!({
        "mode": "strict",
        "architecture": { "roots": ["src"], "rules": {"forbidden": [{
            "name": "forbidden-import", "severity": severity,
            "from": { "path": "^src/index" }, "to": { "path": "^src/blocked" }
        }]}}
    });
    fs::write(root.join(".lint-gate/policy.json"), config.to_string()).unwrap();
    fs::write(root.join("src/blocked.ts"), "export const a = 1;").unwrap();
    fs::write(root.join("src/index.ts"), before).unwrap();
    let base = commit(root, "policy and imports");
    fs::write(root.join("src/index.ts"), after).unwrap();
    fs::write(
        root.join(".lint-gate/policy.json"),
        r#"{"mode":"report-only"}"#,
    )
    .unwrap();
    let head = commit(root, "candidate cannot relax the rule");
    fs::write(root.join("src/index.ts"), "export const ignored = 1;").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .current_dir(root)
        .env("LINT_GATE_DEPCRUISE", engine)
        .args(["source-scan", "--base", &base, "--head", &head])
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
    (output.status.code().unwrap(), report)
}

#[test]
fn source_compares_committed_imports_and_blocks_retained_violations() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let good = "export const b = 1;";
    let bad = "import './blocked';";
    for (before, after, code, added, removed, same) in [
        (good, bad, 1, 1, 0, 0),
        (bad, good, 0, 0, 1, 0),
        (bad, bad, 1, 0, 0, 1),
        (good, good, 0, 0, 0, 0),
    ] {
        let (status, report) = source_architecture(&engine, before, after, "error");
        assert_eq!(status, code, "{report}");
        assert_eq!(report["comparison"]["status"], "complete");
        let delta = &report["comparison"]["architecture"];
        assert_eq!(delta["added"].as_array().unwrap().len(), added);
        assert_eq!(delta["removed"].as_array().unwrap().len(), removed);
        assert_eq!(delta["unchanged"], same);
    }
}

#[test]
fn source_never_passes_an_unresolved_graph_on_either_side() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let good = "export const b = 1;";
    let unknown = "import './unknown';";
    for (before, after) in [(good, unknown), (unknown, good)] {
        let (status, report) = source_architecture(&engine, before, after, "error");
        assert_eq!(status, 2, "{report}");
        assert_eq!(report["comparison"]["status"], "unavailable");
        assert!(report["comparison"]["architecture"].is_null());
        let diagnostics = if before == unknown {
            &report["comparison"]["base_diagnostics"]
        } else {
            &report["diagnostics"]
        };
        assert_eq!(diagnostics[0]["kind"], "architecture_output");
    }
}

#[test]
fn source_keeps_architecture_warnings_visible_without_blocking() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let (code, report) = source_architecture(
        &engine,
        "export const b = 1;",
        "import './blocked';",
        "warn",
    );
    assert_eq!(code, 0, "{report}");
    let item = &report["comparison"]["architecture"]["added"][0];
    assert_eq!(item["severity"], "warn");
    assert_eq!(item["rule"], "dependency-cruiser/forbidden-import");
    assert_eq!(item["target"], "src/blocked.ts");
}

#[test]
fn source_requires_the_pinned_architecture_engine() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("absent");
    let (code, report) = source_architecture(
        missing.as_os_str(),
        "export const b = 1;",
        "export const b = 2;",
        "error",
    );
    assert_eq!(code, 2, "{report}");
    assert_eq!(report["comparison"]["status"], "unavailable");
    assert_eq!(
        report["comparison"]["base_diagnostics"][0]["kind"],
        "architecture_tool"
    );
    assert_eq!(report["diagnostics"][0]["kind"], "architecture_tool");
}

#[test]
fn source_preserves_typed_tuple_labels_and_inline_import_queries() {
    let fixture = Fixture::new("strict", "fn a() {}", "fn b() {}");
    let root = fixture.repo.path();
    fs::write(
        root.join(".lint-gate/policy.json"),
        r#"{"mode":"strict","allow_empty":false}"#,
    )
    .unwrap();
    let valid = r#"type Entry = readonly [key: number, symbol: string,];
        async function copy(original: any) {
            return { ...(await original<typeof import("node:fs")>()) };
        }"#;
    for ext in ["ts", "tsx"] {
        fs::write(root.join(format!("catalog.{ext}")), valid).unwrap();
    }
    let base = commit(root, "typed labels and module query");
    for (suffix, expected) in [("export const answer = 42;", 0), ("function broken( {", 2)] {
        fs::write(root.join("catalog.ts"), format!("{valid}\n{suffix}")).unwrap();
        let head = commit(root, "check both typed trees");
        let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
            .current_dir(root)
            .args(["source-scan", "--base", &base, "--head", &head])
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(expected), "{report}");
        assert_eq!(
            report["comparison"]["base_diagnostics"],
            serde_json::json!([])
        );
        if expected == 2 {
            assert_eq!(report["diagnostics"][0]["kind"], "parse_error");
        } else {
            assert_eq!(report["comparison"]["status"], "complete");
            assert_eq!(report["files_scanned"], 3);
        }
    }
}

#[cfg(unix)]
#[test]
fn sha256_comparison_keeps_unchanged_files_and_ignores_checkout_and_archive_substitutions() {
    use std::os::unix::fs::symlink;
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    git(root, &["init", "-q", "--object-format=sha256"]);
    git(root, &["config", "user.name", "Fixture"]);
    git(root, &["config", "user.email", "fixture@example.invalid"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    fs::create_dir(root.join(".lint-gate")).unwrap();
    fs::write(
        root.join(".lint-gate/policy.json"),
        r#"{"mode":"strict","limits":{"rust":1}}"#,
    )
    .unwrap();
    fs::write(root.join(".gitattributes"), "*.rs export-ignore\n").unwrap();
    fs::write(root.join("stable.rs"), VIOLATION).unwrap();
    fs::write(root.join("gone.rs"), CLEAN).unwrap();
    fs::write(root.join("odd\tname\n.dat"), [0, 255, 0]).unwrap();
    fs::write(root.join("empty.dat"), []).unwrap();
    symlink("stable.rs", root.join("alias.rs")).unwrap();
    let base = commit(root, "unchanged violation");
    fs::rename(root.join("gone.rs"), root.join("moved.rs")).unwrap();
    fs::write(root.join("new.rs"), "fn added() { if true {} }").unwrap();
    let head = commit(root, "add another violation and move clean code");
    fs::write(root.join("new.rs"), CLEAN).unwrap();
    fs::write(root.join("stable.rs"), CLEAN).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .current_dir(root)
        .args(["source-scan", "--base", &base, "--head", &head])
        .output()
        .unwrap();
    assert_eq!(base.len(), 64);
    assert_eq!(
        run.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(report["files_scanned"], 3);
    let paths = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["path"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(paths, ["new.rs", "stable.rs"]);
    assert_eq!(report["comparison"]["status"], "complete");
}
