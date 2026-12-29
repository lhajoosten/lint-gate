//! Replay the packaged CLI's contracts against named fixtures.
mod common;

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Step {
    files: BTreeMap<String, Option<Entry>>,
    args: Vec<String>,
    status: i32,
    stdout: Value,
    stderr: Value,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Text {
        text: String,
    },
    Repeated {
        prefix: String,
        repeat: String,
        count: usize,
        suffix: String,
    },
    Bytes {
        bytes: Vec<u8>,
    },
    Zeroes {
        zero_bytes: u64,
    },
    Symlink {
        symlink: String,
    },
    Directory {
        directory: bool,
        mode: Option<u32>,
    },
    Unreadable {
        unreadable: bool,
        mode: u32,
    },
}

fn substitute(text: &str, trees: &[PathBuf; 2]) -> String {
    text.replace("$TREE0", &trees[0].to_string_lossy())
        .replace("$TREE1", &trees[1].to_string_lossy())
}

fn normalized(bytes: &[u8], trees: &[PathBuf; 2]) -> Value {
    if bytes.is_empty() {
        return Value::Null;
    }
    let mut text = String::from_utf8(bytes.to_vec()).unwrap();
    for (index, path) in trees.iter().enumerate() {
        text = text.replace(&*path.to_string_lossy(), &format!("$TREE{index}"));
    }
    serde_json::from_str(&text).unwrap_or(Value::String(text))
}

#[cfg(unix)]
fn permissions(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(not(unix))]
fn permissions(_: &Path, _: u32) {}

fn prepare(trees: &[PathBuf; 2], entries: &BTreeMap<String, Option<Entry>>) {
    for (name, value) in entries.iter().rev() {
        if value.is_none() {
            let path = PathBuf::from(substitute(name, trees));
            if path.symlink_metadata().unwrap().is_dir() {
                fs::remove_dir(path).unwrap();
            } else {
                fs::remove_file(path).unwrap();
            }
        }
    }
    for (name, value) in entries {
        let Some(value) = value else { continue };
        let path = PathBuf::from(substitute(name, trees));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        match value {
            Entry::Text { text } => fs::write(path, text).unwrap(),
            Entry::Repeated {
                prefix,
                repeat,
                count,
                suffix,
            } => {
                fs::write(path, format!("{prefix}{}{suffix}", repeat.repeat(*count))).unwrap();
            }
            Entry::Bytes { bytes } => fs::write(path, bytes).unwrap(),
            Entry::Zeroes { zero_bytes } => {
                File::create(path).unwrap().set_len(*zero_bytes).unwrap()
            }
            Entry::Directory { directory, mode } => {
                assert!(*directory);
                fs::create_dir_all(&path).unwrap();
                if let Some(mode) = mode {
                    permissions(&path, *mode);
                }
            }
            Entry::Unreadable { unreadable, mode } => {
                assert!(*unreadable);
                fs::write(&path, "").unwrap();
                permissions(&path, *mode);
            }
            Entry::Symlink { symlink } => {
                #[cfg(unix)]
                std::os::unix::fs::symlink(substitute(symlink, trees), path).unwrap();
                #[cfg(not(unix))]
                let _ = symlink;
            }
        }
    }
}

fn verify_case(name: &str, fixture: &str, tools: &tempfile::TempDir) {
    #[cfg(not(unix))]
    if matches!(
        name,
        "regular_files_and_symlinks"
            | "all_pass_validates_explicit_paths_without_walking_directories"
    ) {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let trees = [
        directory.path().join("candidate"),
        directory.path().join("base"),
    ];
    for path in &trees {
        fs::create_dir(path).unwrap();
    }
    let steps: Vec<Step> = serde_json::from_str(fixture).unwrap();
    for (index, step) in steps.iter().enumerate() {
        prepare(&trees, &step.files);
        // Root can read chmod 000 files, even on a correctly functioning CLI.
        if step.files.iter().any(|(name, entry)| {
            matches!(entry, Some(Entry::Unreadable { .. }))
                && File::open(substitute(name, &trees)).is_ok()
        }) {
            continue;
        }
        let output = common::command(tools)
            .args(step.args.iter().map(|arg| substitute(arg, &trees)))
            .output()
            .unwrap();
        let context = format!("{name}, step {} ({:?})", index + 1, step.args);
        assert_eq!(
            output.status.code(),
            Some(step.status),
            "{context}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            normalized(&output.stdout, &trees),
            step.stdout,
            "{context}: stdout"
        );
        assert_eq!(
            normalized(&output.stderr, &trees),
            step.stderr,
            "{context}: stderr"
        );
    }
    // A non-root test user must be able to traverse this directory during cleanup.
    let hidden = trees[0].join("hidden");
    if hidden.exists() {
        permissions(&hidden, 0o700);
    }
}

#[test]
fn packaged_cli_contracts() {
    let tools = common::without_python();
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli");
    let mut cases: Vec<_> = fs::read_dir(cases)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    cases.sort();
    for path in cases {
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
            continue;
        }
        verify_case(
            path.file_stem().unwrap().to_str().unwrap(),
            &fs::read_to_string(&path).unwrap(),
            &tools,
        );
    }
}

#[test]
fn python_stubs_and_deterministic_output() {
    let tools = common::without_python();
    let source = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join(".lint-action.json"),
        json!({"mode": "report-only", "limits": {"python": 1}}).to_string(),
    )
    .unwrap();
    fs::write(
        source.path().join("z.pyi"),
        "def choose(x): return 1 if x else 2\n",
    )
    .unwrap();
    fs::write(
        source.path().join("a.py"),
        "def ready(x): return x or False\n",
    )
    .unwrap();
    let scan = |selection: &[&str]| {
        let result = common::command(&tools)
            .args(["scan", "--root"])
            .arg(source.path())
            .args(selection)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        result.stdout
    };
    let output = scan(&[]);
    assert_eq!(
        output,
        scan(&["--", "z.pyi", "a.py", "z.pyi", ".lint-action.json"])
    );
    let report: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["findings"][1]["path"], "z.pyi");
    assert_eq!(report["findings"][1]["language"], "python");
    assert_eq!(report["findings"][1]["score"], 2);
}

#[test]
fn finally_exit_contract() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let tools = common::without_python();
    let run = |args: &[&str], expected| {
        let result = common::command(&tools)
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    let config = dir.join(".lint-action.json");
    let policy = json!({"mode":"report-only", "limits":{}, "finally_exit":true});
    fs::write(&config, policy.to_string()).unwrap();
    for ext in ["ts", "tsx"] {
        fs::write(
            dir.join(format!("file.{ext}")),
            "function f() { try { run(); } finally { return 42; } }\n",
        )
        .unwrap();
    }
    fs::write(
        dir.join("file.py"),
        "def f():\n    try: run()\n    finally: return 42\n",
    )
    .unwrap();
    let report = run(&["scan"], 0);
    assert_eq!(report["format_version"], 3);
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3);
    for (item, path, line, start, end) in [
        (&findings[0], "file.py", 3, 14, 23),
        (&findings[1], "file.ts", 1, 41, 51),
        (&findings[2], "file.tsx", 1, 41, 51),
    ] {
        assert_eq!(item["path"], path);
        assert_eq!(item["rule"], "finally-exit");
        assert_eq!(item["status"], "reported");
        assert_eq!(item["transfer"], "return");
        let message = item["message"].as_str().unwrap();
        assert!(message.contains("exception") && message.contains("return"));
        assert_eq!(
            item["range"],
            json!({"start":{"line":line,"column":start},"end":{"line":line,"column":end}})
        );
        assert!(item.get("score").is_none() && item.get("limit").is_none());
    }
    let baseline = run(&["baseline"], 0);
    assert_eq!(baseline["entries"], json!([]));
    fs::write(dir.join(".lint-action-baseline.json"), baseline.to_string()).unwrap();
    let mut policy = policy;
    policy["mode"] = json!("baseline");
    fs::write(config, policy.to_string()).unwrap();
    let enforced = run(&["scan"], 1);
    assert!(
        enforced["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["status"] == "blocking")
    );
}

#[test]
fn compare_finally_exits_under_base_policy() {
    let base = tempfile::tempdir().unwrap();
    let candidate = tempfile::tempdir().unwrap();
    let tools = common::without_python();
    fs::write(
        base.path().join(".lint-action.json"),
        r#"{"mode":"strict","finally_exit":true,"limits":{}}"#,
    )
    .unwrap();
    fs::write(
        candidate.path().join(".lint-action.json"),
        r#"{"mode":"report-only","finally_exit":false}"#,
    )
    .unwrap();
    let unsafe_source = "def f():\n    try: run()\n    finally: return 0\n";
    let safe_source = "def f():\n    try: run()\n    finally: close()\n";
    for (file, before, after) in [
        ("new.py", safe_source, unsafe_source),
        ("removed.py", unsafe_source, safe_source),
        ("unchanged.py", unsafe_source, unsafe_source),
    ] {
        fs::write(base.path().join(file), before).unwrap();
        fs::write(candidate.path().join(file), after).unwrap();
    }
    let output = common::command(&tools)
        .arg("compare")
        .arg("--root")
        .arg(candidate.path())
        .arg("--base-root")
        .arg(base.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let comparison = &report["comparison"];
    assert_eq!(comparison["format_version"], 2);
    assert_eq!(comparison["unchanged"], 1);
    let changes = comparison["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    for (change, category, side, path) in [
        (&changes[0], "new", "current", "new.py"),
        (&changes[1], "removed", "previous", "removed.py"),
    ] {
        assert_eq!(change["category"], category);
        assert_eq!(change[side]["path"], path);
        assert_eq!(change[side]["transfer"], "return");
        assert!(change[side].get("score").is_none() && change.get("limit").is_none());
    }
}

#[test]
fn empty_handler_contract_and_waivers() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let tools = common::without_python();
    fs::write(
        dir.join(".lint-action.json"),
        r#"{"mode":"strict","limits":{},"empty_handler":true}"#,
    )
    .unwrap();
    fs::write(
        dir.join("file.py"),
        r#"try: run()
except: pass
try: run()
except Exception: ...
try: run()
except FileNotFoundError: pass
try: run()
except Exception: raise
try: run()
except Exception: retry()
try: run()
except* Exception: pass
try: run()
except Exception:
    # lint-gate: allow empty-handler -- expected absence
    pass
try: run()
except Exception:
    # lint-gate: allow empty-handler --
    pass
# lint-gate: allow empty-handler -- outside
try: run()
except Exception: pass
try: run()
except Exception:
# lint-gate: allow empty-handler -- outside suite
    pass
try: run()
except Exception as error: pass
"#,
    )
    .unwrap();
    fs::write(dir.join("file.ts"), r#"try { run() } catch (e) {} try { run() } catch (e) { /* lint-gate: allow empty-handler -- expected */ }
try { run() } catch (e) { // lint-gate: allow empty-handler --
}
// lint-gate: allow empty-handler -- outside
try { run() } catch (e) { /* harmless */ }
try { run() } catch (e) { throw e }
try { run() } catch (e) { const x = "lint-gate: allow empty-handler -- reason"; }
"#).unwrap();
    fs::write(dir.join("file.tsx"), "try { run() } catch (e) {}\n").unwrap();
    let run = || {
        common::command(&tools)
            .current_dir(dir)
            .arg("scan")
            .output()
            .unwrap()
    };
    let output = run();
    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 10, "{findings:#?}");
    assert!(findings.iter().all(|f| f["rule"] == "empty-handler"
        && f["severity"] == "warn"
        && f["status"] == "reported"
        && f.get("score").is_none()));
    assert_eq!(findings[0]["cause"], "bare except");
    assert_eq!(findings[0]["body_shape"], "pass");
    assert_eq!(findings[1]["body_shape"], "ellipsis");
    assert_eq!(findings[0]["range"]["start"], json!({"line":2,"column":1}));
    let mut policy = json!({"mode":"strict","limits":{},"empty_handler":true,"severities":{"empty-handler":"error"}});
    fs::write(dir.join(".lint-action.json"), policy.to_string()).unwrap();
    assert_eq!(run().status.code(), Some(1));
    policy["empty_handler"] = json!(false);
    policy["limits"] = json!({"python":12});
    fs::write(dir.join(".lint-action.json"), policy.to_string()).unwrap();
    let report: Value = serde_json::from_slice(&run().stdout).unwrap();
    assert_eq!(report["format_version"], 2);
    assert_eq!(report["findings"], json!([]));
}

#[test]
fn compare_empty_handlers_under_base_policy() {
    let base = tempfile::tempdir().unwrap();
    let candidate = tempfile::tempdir().unwrap();
    let tools = common::without_python();
    fs::write(base.path().join(".lint-action.json"), r#"{"mode":"strict","limits":{},"empty_handler":true,"severities":{"empty-handler":"error"}}"#).unwrap();
    let unsafe_source = "try: run()\nexcept Exception: pass\n";
    let safe_source = "try: run()\nexcept Exception: raise\n";
    for (file, before, after) in [
        ("new.py", safe_source, unsafe_source),
        ("removed.py", unsafe_source, safe_source),
        ("same.py", unsafe_source, unsafe_source),
    ] {
        fs::write(base.path().join(file), before).unwrap();
        fs::write(candidate.path().join(file), after).unwrap();
    }
    let output = common::command(&tools)
        .args(["compare", "--root"])
        .arg(candidate.path())
        .arg("--base-root")
        .arg(base.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let c = &report["comparison"];
    assert_eq!(c["format_version"], 2);
    assert_eq!(c["unchanged"], 1);
    assert_eq!(c["changes"].as_array().unwrap().len(), 2);
    assert_eq!(c["changes"][0]["category"], "new");
    assert_eq!(c["changes"][0]["current"]["cause"], "except Exception");
    assert_eq!(c["changes"][1]["category"], "removed");
}

#[test]
fn scan_text_and_json_formats_follow_the_gate() {
    let tools = common::without_python();
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let policy = root.join(".lint-action.json");
    let run = |args: &[&str]| {
        common::command(&tools)
            .args(["scan", "--root"])
            .arg(root)
            .args(args)
            .output()
            .unwrap()
    };
    let check = |expected| {
        let default = run(&[]);
        let json = run(&["--format", "json"]);
        let text = run(&["--format", "text"]);
        assert_eq!(default.status.code(), Some(expected));
        assert_eq!(json.status.code(), Some(expected));
        assert_eq!(text.status.code(), Some(expected));
        assert_eq!(default.stdout, json.stdout);
        let _: Value = serde_json::from_slice(&json.stdout).unwrap();
        assert!(text.stderr.is_empty());
        assert!(!text.stdout.contains(&0x1b));
        String::from_utf8(text.stdout).unwrap()
    };

    fs::write(&policy, r#"{"mode":"strict","limits":{"typescript":1}}"#).unwrap();
    fs::write(root.join("a.ts"), "function a() { return 1; }\n").unwrap();
    assert!(check(0).contains("passed: 1 file(s) scanned"));

    let source =
        "function a(x: number) {\n if (x) {\n  if (x > 1) { return x; }\n }\n return 0;\n}\n";
    fs::write(root.join("a.ts"), source).unwrap();
    let baseline = common::command(&tools)
        .args(["baseline", "--root"])
        .arg(root)
        .output()
        .unwrap();
    assert!(baseline.status.success());
    fs::write(root.join(".lint-action-baseline.json"), baseline.stdout).unwrap();
    fs::write(&policy, r#"{"mode":"baseline","limits":{"typescript":1},"cognitive_limits":{"typescript":1},"duplication":{"minimum_tokens":10},"finally_exit":true,"severities":{"cognitive-complexity":"warn"}}"#).unwrap();
    fs::write(
        root.join("b.ts"),
        source.replace("function a", "function b"),
    )
    .unwrap();
    fs::write(
        root.join("c.ts"),
        "function c() { try { run(); } finally { return 42; } }\n",
    )
    .unwrap();
    let text = check(1);
    assert!(
        text.find("blocking").unwrap() < text.find("baselined").unwrap(),
        "{text}"
    );
    assert!(
        text.contains("a.ts:1:1: baselined cyclomatic-complexity: score"),
        "{text}"
    );
    assert!(
        text.contains("advisory cognitive-complexity: score"),
        "{text}"
    );
    assert!(text.contains("line 3: if +2"), "{text}");
    assert!(
        text.contains("blocking source-duplication: score"),
        "{text}"
    );
    assert!(text.contains("duplicate: b.ts:"), "{text}");
    assert!(text.contains("blocking finally-exit:"), "{text}");
    assert!(text.contains("suppress an exception"), "{text}");
    assert!(text.contains("blocked: 3 file(s) scanned"), "{text}");

    fs::write(root.join("bad.ts"), "function {\n").unwrap();
    let text = check(2);
    assert!(text.contains("diagnostic bad.ts:"), "{text}");
    assert!(text.contains("parse_error"), "{text}");
    assert!(text.contains("incomplete:"), "{text}");

    #[cfg(unix)]
    {
        fs::remove_file(root.join("bad.ts")).unwrap();
        fs::write(root.join("bad\u{1b}[31m.ts"), "function {\n").unwrap();
        let text = check(2);
        assert!(text.contains(r"bad\u{1b}[31m.ts"), "{text}");
    }
    fs::write(&policy, "invalid").unwrap();
    let text = check(2);
    assert!(text.contains("invalid_config"), "{text}");
    assert!(text.contains("incomplete:"), "{text}");
}

#[test]
fn policy_preview_is_advisory_and_trusted_comparison_still_blocks() {
    let base = tempfile::tempdir().unwrap();
    let candidate = tempfile::tempdir().unwrap();
    let tools = common::without_python();
    let root = candidate.path();
    let file = "def f(x):\n    if x: return 1\n    return 0\n";
    fs::write(root.join("debt.py"), file).unwrap();
    fs::write(base.path().join("clean.py"), "def ok():\n    return 0\n").unwrap();
    let config = r#"{"mode":"baseline","limits":{"python":1}}"#;
    fs::write(base.path().join("policy.json"), config).unwrap();
    fs::write(root.join("proposed.json"), config).unwrap();
    let empty = r#"{"scoring_version":1,"entries":[]}"#;
    fs::write(base.path().join("baseline.json"), empty).unwrap();
    let generated = common::command(&tools)
        .args(["baseline", "--root"])
        .arg(root)
        .arg("--config")
        .arg(root.join("proposed.json"))
        .output()
        .unwrap();
    assert!(generated.status.success());
    fs::write(root.join("proposed-baseline.json"), &generated.stdout).unwrap();
    let invoke = || {
        common::command(&tools)
            .args(["policy-preview", "--root"])
            .arg(root)
            .arg("--base-config")
            .arg(base.path().join("policy.json"))
            .arg("--base-baseline")
            .arg(base.path().join("baseline.json"))
            .arg("--proposed-config")
            .arg(root.join("proposed.json"))
            .arg("--proposed-baseline")
            .arg(root.join("proposed-baseline.json"))
            .output()
            .unwrap()
    };
    let output = invoke();
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["complete"], true);
    assert!(
        value["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["disposition"] == "waiver_gained"
                && c["base"]["status"] == "blocking"
                && c["proposed"]["status"] == "baselined")
    );
    assert_eq!(
        fs::read(root.join("proposed-baseline.json")).unwrap(),
        generated.stdout
    );
    let comparison = common::command(&tools)
        .args(["compare", "--root"])
        .arg(root)
        .arg("--base-root")
        .arg(base.path())
        .arg("--config")
        .arg(base.path().join("policy.json"))
        .arg("--baseline")
        .arg(base.path().join("baseline.json"))
        .output()
        .unwrap();
    assert_eq!(comparison.status.code(), Some(1));
    fs::write(root.join("proposed-baseline.json"), "invalid").unwrap();
    let output = invoke();
    assert_eq!(output.status.code(), Some(2));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["complete"], false);
    assert_eq!(
        value["proposed"]["report"]["diagnostics"][0]["kind"],
        "invalid_baseline"
    );
    assert!(value.get("changes").is_none());
}

#[test]
fn policy_preview_reports_dropped_coverage_and_empty_selection() {
    let tree = tempfile::tempdir().unwrap();
    let tools = common::without_python();
    let root = tree.path();
    fs::create_dir(root.join("old")).unwrap();
    fs::write(root.join("old/a.py"), "def f(x):\n    if x: return 1\n").unwrap();
    fs::write(root.join("old/clean.py"), "def f():\n    return 1\n").unwrap();
    fs::write(root.join("keep.py"), "def g():\n    return 1\n").unwrap();
    fs::write(
        root.join("base.json"),
        r#"{"mode":"strict","limits":{"python":1}}"#,
    )
    .unwrap();
    fs::write(
        root.join("new.json"),
        r#"{"mode":"strict","limits":{"python":1},"exclude":["old"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("baseline.json"),
        r#"{"scoring_version":1,"entries":[]}"#,
    )
    .unwrap();
    let invoke = || {
        common::command(&tools)
            .args(["policy-preview", "--root"])
            .arg(root)
            .arg("--base-config")
            .arg(root.join("base.json"))
            .arg("--base-baseline")
            .arg(root.join("baseline.json"))
            .arg("--proposed-config")
            .arg(root.join("new.json"))
            .arg("--proposed-baseline")
            .arg(root.join("baseline.json"))
            .output()
            .unwrap()
    };
    let output = invoke();
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        value["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["disposition"] == "coverage_dropped")
    );
    assert!(
        value["coverage_changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["path"] == "old/clean.py"
                && c["rule"] == "cyclomatic-complexity"
                && c["proposed"] == false)
    );
    fs::write(
        root.join("new.json"),
        r#"{"mode":"strict","limits":{"python":1},"include":["missing/**"]}"#,
    )
    .unwrap();
    let output = invoke();
    assert_eq!(output.status.code(), Some(2));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        value["proposed"]["report"]["diagnostics"][0]["kind"],
        "empty_scan"
    );
    assert!(value.get("coverage_changes").is_none());

    fs::write(
        root.join("new.json"),
        r#"{"mode":"strict","limits":{"python":1},"include":["missing/**"],"allow_empty":true}"#,
    )
    .unwrap();
    let output = invoke();
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["complete"], true);
    assert_eq!(value["proposed"]["report"]["files_scanned"], 0);
    assert_eq!(value["proposed"]["report"]["diagnostics"], json!([]));
}

#[test]
fn policy_preview_reports_thresholds_severities_and_all_rule_types() {
    let tree = tempfile::tempdir().unwrap();
    let tools = common::without_python();
    let root = tree.path();
    let source = "function f(x: number) {\n try { if (x) { if (x > 1) { return x + 1; } }\n return x + 2; } finally { return 3; }\n}\n";
    fs::write(root.join("a.ts"), source).unwrap();
    fs::write(root.join("b.ts"), source.replace("f(", "g(")).unwrap();
    fs::write(root.join("empty.py"), "try: run()\nexcept Exception: pass\n\ndef choose(x, y):\n    if x:\n        if y:\n            return 1\n    return 0\n").unwrap();
    fs::write(root.join("base.json"), r#"{"mode":"strict","limits":{"typescript":5,"python":5},"cognitive_limits":{"typescript":5,"python":5},"callable_line_limits":{"typescript":10},"empty_handler":true,"duplication":{"minimum_tokens":10},"finally_exit":true}"#).unwrap();
    fs::write(root.join("new.json"), r#"{"mode":"strict","limits":{"typescript":1,"python":5},"cognitive_limits":{"typescript":1,"python":1},"callable_line_limits":{"typescript":1},"duplication":{"minimum_tokens":10},"finally_exit":true,"severities":{"finally-exit":"warn","source-duplication":"warn"}}"#).unwrap();
    fs::write(
        root.join("baseline.json"),
        r#"{"scoring_version":1,"entries":[]}"#,
    )
    .unwrap();
    let output = common::command(&tools)
        .args(["policy-preview", "--root"])
        .arg(root)
        .arg("--base-config")
        .arg(root.join("base.json"))
        .arg("--base-baseline")
        .arg(root.join("baseline.json"))
        .arg("--proposed-config")
        .arg(root.join("new.json"))
        .arg("--proposed-baseline")
        .arg(root.join("baseline.json"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let changes = value["changes"].as_array().unwrap();
    for rule in ["cyclomatic-complexity", "cognitive-complexity"] {
        assert!(
            changes.iter().any(|c| c["proposed"]["rule"] == rule
                && c["base_limit"] == 5
                && c["proposed_limit"] == 1
                && c["base_outcome"] == "not_reported"
                && c["proposed_outcome"] == "blocking"),
            "{rule}: {value}"
        );
    }
    for rule in ["source-duplication", "finally-exit"] {
        assert!(
            changes.iter().any(|c| c["proposed"]["rule"] == rule
                && c["disposition"] == "error_to_warn"
                && c["base_outcome"] == "blocking"
                && c["proposed_outcome"] == "reported"),
            "{rule}: {value}"
        );
    }
    assert!(
        changes
            .iter()
            .any(|c| c["proposed"]["rule"] == "callable-lines"
                && c["base_limit"] == 10
                && c["proposed_limit"] == 1
                && c["proposed_outcome"] == "blocking"),
        "{value}"
    );
    assert!(
        changes
            .iter()
            .any(|c| c["proposed"]["rule"] == "cognitive-complexity"
                && c["proposed"]["language"] == "python"
                && c["proposed_outcome"] == "blocking"),
        "{value}"
    );
    assert!(
        changes.iter().any(|c| c["base"]["rule"] == "empty-handler"
            && c["disposition"] == "coverage_dropped"
            && c["proposed_outcome"] == "not_covered"),
        "{value}"
    );
    assert!(
        value["coverage_changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["path"] == "empty.py"
                && c["rule"] == "empty-handler"
                && c["base"] == true
                && c["proposed"] == false),
        "{value}"
    );
    assert_eq!(value["base_gate"], "blocking");
    assert_eq!(value["proposed_gate"], "blocking");
}

#[test]
fn python_cognitive_opt_in_threshold_severity_and_baseline() {
    let root = tempfile::tempdir().unwrap();
    let tools = common::without_python();
    let dir = root.path();
    let policy = dir.join(".lint-action.json");
    let source = dir.join("example.py");
    fs::write(&source, "def f(a, b):\n    if a:\n        if b: pass\n").unwrap();
    let configure = |config: Value| fs::write(&policy, config.to_string()).unwrap();
    let run = |command: &str| {
        let output = common::command(&tools)
            .args([command, "--root"])
            .arg(dir)
            .output()
            .unwrap();
        (
            output.status.code().unwrap(),
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        )
    };
    configure(json!({"mode":"strict", "limits":{"python":100}}));
    assert!(run("scan").1["findings"].as_array().unwrap().is_empty());
    assert!(run("baseline").1["entries"].as_array().unwrap().is_empty());
    configure(json!({"mode":"strict", "limits":{"python":100}, "cognitive_limits":{"python":3}}));
    assert!(run("scan").1["findings"].as_array().unwrap().is_empty());
    configure(
        json!({"mode":"strict", "limits":{"python":100}, "cognitive_limits":{"python":2}, "severities":{"cognitive-complexity":"warn"}}),
    );
    let (status, report) = run("scan");
    assert_eq!(status, 0);
    assert_eq!(report["findings"][0]["severity"], "warn");
    assert_eq!(report["findings"][0]["status"], "reported");
    configure(json!({"mode":"strict", "limits":{"python":100}, "cognitive_limits":{"python":2}}));
    let (status, report) = run("scan");
    assert_eq!(status, 1);
    assert_eq!(report["findings"][0]["status"], "blocking");
    let (_, baseline) = run("baseline");
    fs::write(dir.join(".lint-action-baseline.json"), baseline.to_string()).unwrap();
    configure(json!({"mode":"baseline", "limits":{"python":100}, "cognitive_limits":{"python":2}}));
    let (status, report) = run("scan");
    assert_eq!(status, 0);
    assert_eq!(report["findings"][0]["status"], "baselined");
    fs::write(
        &source,
        "def f(a, b):\n    if a:\n        if b:\n            if a: pass\n",
    )
    .unwrap();
    let (status, report) = run("scan");
    assert_eq!(status, 1);
    assert_eq!(report["findings"][0]["status"], "blocking");
    assert_eq!(report["findings"][0]["score"], 6);
}

#[test]
fn explanations_group_decisions_without_changing_scores() {
    let tools = common::without_python();
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    fs::write(
        root.join(".lint-action.json"),
        r#"{"mode":"strict","limits":{"rust":1,"python":1,"typescript":1,"tsx":1}}"#,
    )
    .unwrap();
    for (name, source) in [
        ("f.rs", "fn f(x:bool){ if x && x {} if x {} }"),
        ("f.py", "def f(x):\n if x and x: pass\n if x: pass\n"),
        ("f.ts", "function f(x:boolean){ if(x && x){} if(x){} }"),
        ("f.tsx", "function f(x:boolean){ if(x && x){} if(x){} }"),
    ] {
        fs::write(root.join(name), source).unwrap();
    }
    let scan = |args: &[&str]| {
        let result = common::command(&tools)
            .arg("scan")
            .arg("--root")
            .arg(root)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    let mut explained = scan(&["--explain"]);
    let items = explained["findings"].as_array_mut().unwrap();
    assert_eq!(items.len(), 4);
    for f in items {
        assert_eq!(f["score"], 4);
        let groups = f.as_object_mut().unwrap().remove("contributions").unwrap();
        assert_eq!(groups[0]["construct"], "branch");
        assert_eq!(groups[0]["points"], 2);
        assert_eq!(groups[1]["construct"], "short circuit");
        assert_eq!(groups[1]["points"], 1);
    }
    assert_eq!(explained, scan(&[]));
}

#[test]
fn text_keeps_each_python_rule_at_its_reported_location() {
    let tools = common::without_python();
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    fs::write(
        root.join(".lint-action.json"),
        json!({
            "mode":"strict", "limits":{}, "empty_handler":true,
            "callable_line_limits":{"python":1}, "parameter_limits":{"python":1},
            "nesting_limits":{"python":1},
            "severities":{"empty-handler":"error"}
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        root.join("service.py"),
        "def update(source, target):\n    if source:\n        if target:\n            try:\n                target.write(source)\n            except Exception:\n                pass\n",
    ).unwrap();
    let run = |format| {
        let output = common::command(&tools)
            .current_dir(root)
            .args(["scan", "--format", format])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stderr.is_empty());
        output.stdout
    };
    let report: Value = serde_json::from_slice(&run("json")).unwrap();
    let text = String::from_utf8(run("text")).unwrap();
    for rule in [
        "empty-handler",
        "parameter-count",
        "nesting-depth",
        "callable-lines",
    ] {
        let finding = report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["rule"] == rule)
            .unwrap_or_else(|| panic!("{rule}: {report}"));
        assert_eq!(finding["path"], "service.py");
        assert_eq!(finding["status"], "blocking");
        let start = &finding["range"]["start"];
        let location = format!(
            "service.py:{}:{}: blocking {rule}:",
            start["line"], start["column"]
        );
        assert!(
            text.lines().any(|line| line.starts_with(&location)),
            "{location}: {text}"
        );
    }
}
