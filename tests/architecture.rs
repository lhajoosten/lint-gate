use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn file(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn scan(root: &Path, engine: &str, mode: &str, severity: &str) -> (Output, Value) {
    let policy = json!({
        "mode": mode,
        "allow_empty": true,
        "limits": {"typescript": 100},
        "architecture": {
            "roots": ["src"],
            "rules": {"forbidden": [{
                "name": "provider-boundary",
                "severity": severity,
                "from": {"pathNot": "^src/providers/"},
                "to": {"path": "^src/providers/"}
            }]},
            "options": {"tsConfig": {"fileName": "tsconfig.json"}}
        }
    });
    file(root, ".lint-gate/policy.json", &policy.to_string());
    let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .arg("scan")
        .arg("--root")
        .arg(root)
        .env("LINT_GATE_DEPCRUISE", engine)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout).unwrap();
    (output, report)
}

#[test]
fn pinned_engine_checks_imports_and_propagates_modes() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let engine = engine.to_str().unwrap();
    let root = tempfile::tempdir().unwrap();
    file(
        root.path(),
        "tsconfig.json",
        r#"{"compilerOptions":{"baseUrl":".","paths":{"@provider/*":["src/providers/*"]}}}"#,
    );
    file(
        root.path(),
        "src/providers/sdk.ts",
        "export type Token = string;\nexport const sdk = 1;\n",
    );
    file(
        root.path(),
        "src/client.ts",
        "export { sdk } from './providers/sdk';\n",
    );
    file(
        root.path(),
        "src/type-only.ts",
        "import type { Token } from '@provider/sdk';\nexport type T = Token;\n",
    );
    file(
        root.path(),
        "src/providers/allowed.ts",
        "export { sdk } from './sdk';\n",
    );
    let (strict, report) = scan(root.path(), engine, "strict", "error");
    assert_eq!(strict.status.code(), Some(1), "{report}");
    let findings = report["findings"].as_array().unwrap();
    assert!(findings.iter().any(|finding| finding["rule"]
        == "dependency-cruiser/provider-boundary"
        && finding["path"] == "src/client.ts"
        && finding["target"] == "src/providers/sdk.ts"));
    assert!(findings.iter().any(|finding| finding["rule"]
        == "dependency-cruiser/provider-boundary"
        && finding["path"] == "src/type-only.ts"
        && finding["target"] == "src/providers/sdk.ts"));
    assert!(
        !findings
            .iter()
            .any(|finding| finding["path"] == "src/providers/allowed.ts")
    );
    assert!(
        findings
            .iter()
            .filter(|finding| finding["rule"] == "dependency-cruiser/provider-boundary")
            .all(|finding| finding["status"] == "blocking" && finding.get("range").is_none())
    );
    let (report_only, _) = scan(root.path(), engine, "report-only", "error");
    assert_eq!(report_only.status.code(), Some(0));
    let (baseline, _) = scan(root.path(), engine, "baseline", "error");
    assert_eq!(
        baseline.status.code(),
        Some(2),
        "baseline mode requires an existing baseline"
    );
    file(
        root.path(),
        ".lint-gate/baseline.json",
        r#"{"scoring_version":1,"entries":[]}"#,
    );
    let (baseline, _) = scan(root.path(), engine, "baseline", "error");
    assert_eq!(baseline.status.code(), Some(1));
    let (warning, _) = scan(root.path(), engine, "strict", "warn");
    assert_eq!(warning.status.code(), Some(0));
}

#[test]
fn pinned_engine_accepts_node_core_modules_and_keeps_real_findings() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    file(root.path(), "tsconfig.json", "{}");
    file(
        root.path(),
        "src/providers/sdk.ts",
        "export const sdk = 1;\n",
    );
    file(
        root.path(),
        "src/client.ts",
        "import fs from 'node:fs';\nimport path from 'path';\nimport { sdk } from './providers/sdk';\nexport const values = [fs, path, sdk];\n",
    );
    let (output, report) = scan(root.path(), engine.to_str().unwrap(), "strict", "error");
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert_eq!(report["diagnostics"], json!([]));
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| {
                finding["rule"] == "dependency-cruiser/provider-boundary"
                    && finding["path"] == "src/client.ts"
                    && finding["target"] == "src/providers/sdk.ts"
            })
    );
}

#[test]
fn missing_runtime_is_an_incomplete_scan() {
    let root = tempfile::tempdir().unwrap();
    file(root.path(), "src/index.ts", "export const value = 1;\n");
    file(root.path(), "tsconfig.json", "{}");
    let (output, report) = scan(root.path(), "/not/a/real/depcruise", "strict", "error");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(report["diagnostics"][0]["kind"], "architecture_tool");
}

fn git(root: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

#[test]
fn github_pull_request_uses_the_base_rules() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let runner = tempfile::tempdir().unwrap();
    git(root.path(), &["init", "-q"]);
    git(root.path(), &["config", "user.name", "Fixture"]);
    git(
        root.path(),
        &["config", "user.email", "fixture@example.invalid"],
    );
    file(root.path(), "tsconfig.json", "{}");
    file(
        root.path(),
        "src/providers/sdk.ts",
        "export const sdk = 1;\n",
    );
    file(
        root.path(),
        "src/client.ts",
        "export { sdk } from './providers/sdk';\n",
    );
    let (_, trusted) = scan(root.path(), engine.to_str().unwrap(), "strict", "error");
    assert_eq!(trusted["findings"][0]["status"], "blocking");
    file(
        root.path(),
        ".lint-gate-coverage.json",
        r#"{"mode":"strict","minimum":100,"include":["src/**/*.ts"]}"#,
    );
    git(root.path(), &["add", "."]);
    git(root.path(), &["commit", "-qm", "fixture"]);
    let base = git(root.path(), &["rev-parse", "HEAD"]);
    let trace = runner.path().join("trace.lcov");
    fs::write(&trace, "").unwrap();
    let gate = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .args(["gate", "--root"])
        .arg(root.path())
        .args([
            "--base",
            &base,
            "--candidate",
            &base,
            "--evidence-revision",
            &base,
            "--lcov",
        ])
        .arg(&trace)
        .env("LINT_GATE_DEPCRUISE", &engine)
        .output()
        .unwrap();
    assert_eq!(gate.status.code(), Some(1), "{gate:?}");
    let result: Value = serde_json::from_slice(&gate.stdout).unwrap();
    assert_eq!(result["gate"]["coverage"]["status"], "not_applicable");
    assert_eq!(result["gate"]["source"], "blocking");
    assert_eq!(
        result["findings"][0]["rule"],
        "dependency-cruiser/provider-boundary"
    );
    file(
        root.path(),
        ".lint-gate/policy.json",
        r#"{"mode":"report-only"}"#,
    );
    let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .arg("github-scan")
        .env("GITHUB_WORKSPACE", root.path())
        .env("RUNNER_TEMP", runner.path())
        .env("GITHUB_EVENT_NAME", "pull_request")
        .env("LINT_GATE_PR_BASE", base)
        .env("LINT_GATE_DEPCRUISE", engine)
        .env("GITHUB_STEP_SUMMARY", runner.path().join("summary"))
        .env("GITHUB_OUTPUT", runner.path().join("output"))
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let summary = fs::read_to_string(runner.path().join("summary")).unwrap();
    assert!(
        summary.contains("dependency-cruiser/provider-boundary"),
        "{summary}"
    );
    assert!(!summary.contains("src/client.ts:0"));
}

#[test]
fn pinned_engine_cycle_matches_direct_output() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    file(root.path(), "src/a.js", "import './b.js';\n");
    file(root.path(), "src/b.js", "import './a.js';\n");
    let rules = json!({"forbidden":[{"name":"no-cycle","severity":"error","from":{},"to":{"circular":true}}]});
    let native = json!({"forbidden":rules["forbidden"],"options":{"tsPreCompilationDeps":true}});
    file(root.path(), "native.json", &native.to_string());
    let policy =
        json!({"mode":"strict","allow_empty":true,"architecture":{"roots":["src"],"rules":rules}});
    file(root.path(), ".lint-gate/policy.json", &policy.to_string());
    let direct = Command::new(&engine)
        .current_dir(root.path())
        .args(["--config", "native.json", "--output-type", "json", "src"])
        .output()
        .unwrap();
    let direct: Value = serde_json::from_slice(&direct.stdout).unwrap();
    let lint = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .arg("scan")
        .arg("--root")
        .arg(root.path())
        .env("LINT_GATE_DEPCRUISE", &engine)
        .output()
        .unwrap();
    assert_eq!(
        lint.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
    let lint: Value = serde_json::from_slice(&lint.stdout).unwrap();
    assert_eq!(
        lint["findings"].as_array().unwrap().len(),
        direct["summary"]["violations"].as_array().unwrap().len()
    );
    for violation in direct["summary"]["violations"].as_array().unwrap() {
        assert!(lint["findings"].as_array().unwrap().iter().any(|finding| {
            finding["rule"] == "dependency-cruiser/no-cycle"
                && finding["path"] == violation["from"]
                && finding["target"] == violation["to"]
                && *finding["cycle"].as_array().unwrap()
                    == violation["cycle"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|item| item["name"].clone())
                        .collect::<Vec<_>>()
        }));
    }
}

#[test]
fn release_log_sdk_ownership_rule_matches_direct_engine() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    for package in ["ai", "@ai-sdk/provider"] {
        file(
            root.path(),
            &format!("node_modules/{package}/package.json"),
            &json!({"name":package,"version":"1.0.0","main":"index.js","types":"index.d.ts"})
                .to_string(),
        );
        file(
            root.path(),
            &format!("node_modules/{package}/index.js"),
            "export const sdk = 1;\n",
        );
        file(
            root.path(),
            &format!("node_modules/{package}/index.d.ts"),
            "export declare const sdk: number;\n",
        );
    }
    file(
        root.path(),
        "src/text-generation.ts",
        "export { sdk } from 'ai';\n",
    );
    file(root.path(), "src/client.ts", "export { sdk } from 'ai';\n");
    file(
        root.path(),
        "src/provider.ts",
        "export { sdk } from '@ai-sdk/provider';\n",
    );
    file(
        root.path(),
        "tsconfig.json",
        r#"{"compilerOptions":{"module":"NodeNext","moduleResolution":"NodeNext"}}"#,
    );
    let rules = json!({"forbidden":[{"name":"text-generation-owns-ai-sdk","severity":"error", "from":{"path":"^src/.*\\.(?:ts|tsx|mts|cts)$","pathNot":"^src/text-generation\\.ts$"},"to":{"path":"(^|/)node_modules/(?:ai|@ai-sdk/[^/]+)(?:/|$)"}}]});
    let options = json!({"tsConfig":{"fileName":"tsconfig.json"},"tsPreCompilationDeps":true,"doNotFollow":{"path":"node_modules"}});
    file(
        root.path(),
        "native.json",
        &json!({"forbidden":rules["forbidden"],"options":options}).to_string(),
    );
    file(root.path(), ".lint-gate/policy.json", &json!({"mode":"strict","limits":{"typescript":100},"architecture":{"roots":["src"],"rules":rules,"options":options}}).to_string());
    let direct = Command::new(&engine)
        .current_dir(root.path())
        .args(["--config", "native.json", "--output-type", "json", "src"])
        .output()
        .unwrap();
    let direct: Value = serde_json::from_slice(&direct.stdout).unwrap();
    let lint = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .arg("scan")
        .arg("--root")
        .arg(root.path())
        .env("LINT_GATE_DEPCRUISE", &engine)
        .output()
        .unwrap();
    assert_eq!(
        lint.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
    let lint: Value = serde_json::from_slice(&lint.stdout).unwrap();
    let findings = lint["findings"].as_array().unwrap();
    let violations = direct["summary"]["violations"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings.len(), violations.len());
    git(root.path(), &["init", "-q"]);
    git(root.path(), &["config", "user.name", "Fixture"]);
    git(
        root.path(),
        &["config", "user.email", "fixture@example.invalid"],
    );
    file(root.path(), ".gitignore", "node_modules/\n");
    file(
        root.path(),
        ".lint-gate-coverage.json",
        r#"{"mode":"strict","minimum":100,"include":["src/**/*.ts"]}"#,
    );
    git(root.path(), &["add", "."]);
    git(root.path(), &["commit", "-qm", "fixture"]);
    let sha = git(root.path(), &["rev-parse", "HEAD"]);
    let trace = tempfile::NamedTempFile::new().unwrap();
    let check = || {
        Command::new(env!("CARGO_BIN_EXE_lint-gate"))
            .args(["gate", "--root"])
            .arg(root.path())
            .args([
                "--base",
                &sha,
                "--candidate",
                &sha,
                "--evidence-revision",
                &sha,
                "--lcov",
            ])
            .arg(trace.path())
            .env("LINT_GATE_DEPCRUISE", &engine)
            .output()
            .unwrap()
    };
    let gate = check();
    assert_eq!(
        gate.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&gate.stdout)
    );
    let combined: Value = serde_json::from_slice(&gate.stdout).unwrap();
    assert_eq!(combined["findings"], lint["findings"]);
    file(
        root.path(),
        "src/client.ts",
        "// uncommitted removal of a violation",
    );
    let dirty = check();
    assert_eq!(dirty.status.code(), Some(2));
    for violation in violations {
        assert!(findings.iter().any(|finding| finding["rule"]
            == "dependency-cruiser/text-generation-owns-ai-sdk"
            && finding["path"] == violation["from"]
            && finding["target"] == violation["to"]));
    }
    assert!(
        !findings
            .iter()
            .any(|finding| finding["path"] == "src/text-generation.ts")
    );
}

#[test]
fn candidate_configuration_and_node_options_are_not_executed() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    file(root.path(), "src/index.ts", "export const value = 1;\n");
    file(root.path(), "tsconfig.json", "{}");
    for path in [
        ".pnp.cjs",
        "webpack.config.js",
        "babel.config.js",
        "node_modules/typescript/index.js",
    ] {
        file(
            root.path(),
            path,
            "require('node:fs').writeFileSync('executed', 'unsafe');\nmodule.exports = {};\n",
        );
    }
    file(
        root.path(),
        "node_modules/typescript/package.json",
        r#"{"name":"typescript","version":"5.9.3","main":"index.js"}"#,
    );
    let policy = json!({"mode":"strict","architecture":{"roots":["src"],"rules":{"forbidden":[]}}});
    file(root.path(), ".lint-gate/policy.json", &policy.to_string());
    let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .arg("scan")
        .arg("--root")
        .arg(root.path())
        .env("LINT_GATE_DEPCRUISE", &engine)
        .env(
            "NODE_OPTIONS",
            format!("--require={}", root.path().join(".pnp.cjs").display()),
        )
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(!root.path().join("executed").exists());
}

#[test]
fn pinned_engine_resolves_conditional_exports_after_dependency_installation() {
    let Some(engine) = std::env::var_os("LINT_GATE_TEST_DEPCRUISE") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    file(
        root.path(),
        "src/client.ts",
        "import { sdk } from '@provider/sdk/server';\nexport { sdk };\n",
    );
    let policy = json!({
        "mode":"strict", "limits":{"typescript":100},
        "architecture":{
            "roots":["src"],
            "rules":{"forbidden":[{"name":"provider-boundary","severity":"error","from":{"path":"^src/"},"to":{"path":"node_modules/@provider/sdk/"}}]},
            "options":{"doNotFollow":{"path":"node_modules"},"enhancedResolveOptions":{"exportsFields":["exports"],"conditionNames":["import","default","types"]}}
        }
    });
    file(root.path(), ".lint-gate/policy.json", &policy.to_string());
    let scan = || {
        let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
            .args(["scan", "--root"])
            .arg(root.path())
            .env("LINT_GATE_DEPCRUISE", &engine)
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code(), report)
    };
    let (status, report) = scan();
    assert_eq!(status, Some(2), "{report}");
    assert_eq!(report["diagnostics"][0]["kind"], "architecture_output");
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("unresolved dependencies")
    );
    file(
        root.path(),
        "node_modules/@provider/sdk/package.json",
        r#"{"name":"@provider/sdk","version":"1.0.0","type":"module","exports":{"./server":{"import":{"types":"./dist/server.d.ts","default":"./dist/server.js"}}}}"#,
    );
    file(
        root.path(),
        "node_modules/@provider/sdk/dist/server.d.ts",
        "export declare const sdk: number;\n",
    );
    file(
        root.path(),
        "node_modules/@provider/sdk/dist/server.js",
        "export const sdk = 1;\n",
    );
    let (status, report) = scan();
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(report["diagnostics"], json!([]));
    assert_eq!(
        report["findings"][0]["rule"],
        "dependency-cruiser/provider-boundary"
    );
    assert_eq!(
        report["findings"][0]["target"],
        "node_modules/@provider/sdk/dist/server.d.ts"
    );
}

#[cfg(unix)]
#[test]
fn legacy_runtime_rejects_different_versions_and_truncated_json() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    file(root, "src/app.ts", "export const app = 1;\n");
    file(root, "tsconfig.json", "{}\n");
    let stub = root.join("failure-injection");
    // Only simulate failures. A matching version does not prove that the
    // requested engine completed, even when its exit code is zero.
    for (version, raw, reason) in [
        ("18.9.1", "{}", "architecture_tool"),
        ("17.3.8", r#"{"summary":"#, "architecture_output"),
        ("17.3.8", "{}", "architecture_output"),
    ] {
        fs::write(&stub, format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '{version}'; else printf '%s' '{raw}'; fi\n"
        )).unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        let (output, body) = scan(root, stub.to_str().unwrap(), "strict", "error");
        assert_eq!(output.status.code(), Some(2), "{body}");
        assert_eq!(body["diagnostics"][0]["kind"], reason, "{body}");
        assert_eq!(body["findings"], json!([]));
    }
}
