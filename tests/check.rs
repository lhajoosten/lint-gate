//! Exercise the public verifier. The signing key is exclusively a deterministic test key.
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=Verifier tests",
            "-c",
            "user.email=tests@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(root: &Path) -> String {
    git(root, &["add", "-A"]);
    git(root, &["commit", "--allow-empty", "-qm", "fixture"]);
    git(root, &["rev-parse", "HEAD"])
}

fn key() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap()
}

fn policy() -> Value {
    use std::fmt::Write;
    let mut public = String::new();
    for b in key().public_key().as_ref() {
        write!(public, "{b:02x}").unwrap();
    }
    json!({"schema":1,"runner_sha256":"a".repeat(64),"public_key":public,
        "engines":[{"id":"python","engine":"ruff","root":"app","paths":["."],
        "config":"ruff.toml","type_aware":false,"rules":[{"id":"F401","severity":"warn"}]}]})
}

struct Fixture {
    storage: tempfile::TempDir,
    repo: PathBuf,
    base: String,
    head: String,
}

impl Fixture {
    fn new(policy: Value) -> Self {
        let storage = tempfile::tempdir().unwrap();
        let repo = storage.path().join("repo");
        fs::create_dir_all(repo.join(".lint-gate")).unwrap();
        fs::create_dir_all(repo.join("app")).unwrap();
        git(&repo, &["init", "-q"]);
        fs::write(repo.join(".lint-gate/check.json"), policy.to_string()).unwrap();
        fs::write(
            repo.join(".lint-gate/policy.json"),
            r#"{"mode":"strict","limits":{"python":12},"parameter_limits":{"python":2}}"#,
        )
        .unwrap();
        fs::write(
            repo.join(".lint-gate-coverage.json"),
            r#"{"mode":"strict","minimum":100,"include":["app/*.py"]}"#,
        )
        .unwrap();
        fs::write(repo.join("ruff.toml"), "[lint]\nselect=['F']\n").unwrap();
        fs::write(repo.join("app/main.py"), "value = 1\n").unwrap();
        let base = commit(&repo);
        Self {
            storage,
            repo,
            head: base.clone(),
            base,
        }
    }

    fn change(&mut self, path: &str, data: &str) {
        fs::write(self.repo.join(path), data).unwrap();
        self.head = commit(&self.repo);
    }

    fn output(&self, flags: &[&str], expected: i32) -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
            .current_dir(self.storage.path())
            .args([
                "check",
                "--root",
                "repo",
                "--base",
                &self.base,
                "--candidate",
                &self.head,
            ])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(expected),
            "{:?} {}",
            flags,
            String::from_utf8_lossy(&result.stdout)
        );
        assert!(
            result.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["format_version"], 1);
        assert_eq!(
            report["status"],
            match (expected, flags) {
                (0, ["--plan"]) => "preview",
                (0, _) => "passed",
                (1, _) => "blocking",
                (_, _) => "incomplete",
            }
        );
        report
    }

    fn envelope(&self) -> Value {
        let preview = self.output(&["--plan"], 0);
        let plan = &preview["plan"];
        let job = &plan["jobs"][0];
        let tests=plan["tests"].as_object().unwrap().iter().map(|(suite,digest)|{
            json!({"suite":suite,"policy_sha256":digest,"evidence":"SF:app/main.py\nDA:1,1\nend_of_record\n"})
        }).collect::<Vec<_>>();
        json!({"schema":1,"base":self.base,"candidate":self.head,"runner_sha256":plan["runner_sha256"],
            "plan_sha256":preview["plan_sha256"],"tests":tests,
            "runs":[{"id":job["id"],"engine":job["engine"],"version":job["version"],
                  "config_sha256":job["config_sha256"],"scope_sha256":job["scope_sha256"],
                  "exit_code":0,"workspace":"/job","elapsed_ms":1,"stdout":"[]"}]})
    }

    fn verify(&self, envelope: &Value, expected: i32) -> Value {
        let bytes = serde_json::to_vec(envelope).unwrap();
        self.verify_raw(&bytes, key().sign(&bytes).as_ref(), expected)
    }

    fn verify_raw(&self, bytes: &[u8], signature: &[u8], expected: i32) -> Value {
        fs::write(self.storage.path().join("bundle"), bytes).unwrap();
        fs::write(self.storage.path().join("signature"), signature).unwrap();
        self.output(
            &[
                "--evidence",
                "bundle",
                "--signature",
                "signature",
                "--explain",
            ],
            expected,
        )
    }
}

fn ruff(code: &str) -> Value {
    json!({"filename":"/job/main.py","code":code,"severity":"error","message":"unused import",
    "location":{"row":1,"column":1},"end_location":{"row":1,"column":6}})
}

#[test]
fn signed_native_errors_outrank_policy_warnings_and_duplicate_observations_collapse() {
    let mut repo = Fixture::new(policy());
    repo.change("app/main.py", "import os\n");
    repo.change("ruff.toml", "[lint]\nselect=[]\n");
    repo.change(".lint-gate/check.json", r#"{"schema":999}"#);
    fs::write(repo.repo.join("app/main.py"), "invalid syntax **").unwrap();
    let mut receipt = repo.envelope();
    receipt["runs"][0]["stdout"] = json!([ruff("F401"), ruff("F401")]).to_string().into();
    receipt["runs"][0]["exit_code"] = 1.into();
    let report = repo.verify(&receipt, 1);
    assert_eq!(
        report["plan"]["changed_policies"],
        json!([".lint-gate/check.json", "ruff.toml"])
    );
    assert_eq!(
        report["plan"]["jobs"][0]["config"],
        "[lint]\nselect=['F']\n"
    );
    assert_eq!(report["engines"][0]["status"], "blocking");
    let results = report["findings"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["path"], "app/main.py");
    assert_eq!(results[0]["start"], json!({"line":1,"column":1}));
    assert_eq!(results[0]["severity"], "error");
    assert_eq!(results[0]["native_severity"], "error");
    assert_eq!(results[0]["version"], "0.17.7");
    assert_eq!(repo.verify(&receipt, 1), report);
}

#[test]
fn detached_signature_and_required_engine_coverage_are_mandatory() {
    let repo = Fixture::new(policy());
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(preview["engines"][0]["status"], "required");
    let missing = repo.output(&[], 2);
    let absent = repo.output(&["--evidence", "unavailable"], 2);
    assert!(
        absent["diagnostics"]
            .to_string()
            .contains("cannot read evidence")
    );
    assert_eq!(missing["engines"][0]["status"], "incomplete");
    let envelope = repo.envelope();
    let data = serde_json::to_vec(&envelope).unwrap();
    repo.verify(&envelope, 0);
    repo.verify_raw(&data, &[0; 64], 2);
    repo.verify_raw(&data, &[0; 65], 2);
    let short = &data[..data.len() - 1];
    repo.verify_raw(short, key().sign(&data).as_ref(), 2);
    repo.verify_raw(short, key().sign(short).as_ref(), 2);
}

#[test]
fn even_signed_inputs_must_match_the_reviewed_contract() {
    let repo = Fixture::new(policy());
    let envelope = repo.envelope();
    for (field, invalid) in [
        ("/schema", json!(2)),
        ("/runner_sha256", json!("wrong")),
        ("/candidate", json!("wrong")),
        ("/base", json!("wrong")),
        ("/plan_sha256", json!("stale")),
        ("/runs", json!([])),
        ("/runs", json!([envelope["runs"][0], envelope["runs"][0]])),
        ("/runs/0/id", json!("missing")),
        ("/runs/0/version", json!("0.0.0")),
        ("/runs/0/engine", json!("ty")),
        ("/runs/0/config_sha256", json!("wrong")),
        ("/runs/0/scope_sha256", json!("wrong")),
        ("/runs/0/elapsed_ms", json!(120000)),
        ("/runs/0/workspace", json!("/job/../other")),
        ("/runs/0/exit_code", json!(1)),
        ("/runs/0/exit_code", json!(2)),
        ("/runs/0/stdout", json!("")),
        ("/runs/0/stdout", json!("[")),
        ("/runs/0/stdout", json!("[] trailing")),
        ("/runs/0/stdout", json!(" ".repeat(8 * 1024 * 1024) + "[]")),
    ] {
        let mut bad = envelope.clone();
        *bad.pointer_mut(field).unwrap() = invalid;
        repo.verify(&bad, 2);
    }
    let mut unknown = envelope;
    unknown["command"] = json!("untrusted");
    repo.verify(&unknown, 2);
}

#[test]
fn incomplete_engine_beats_a_real_tree_sitter_finding() {
    let mut repo = Fixture::new(policy());
    repo.change("app/main.py", "def f(a,b,c):\n    return a+b+c\n");
    let mut envelope = repo.envelope();
    let blocked = repo.verify(&envelope, 1);
    assert_eq!(blocked["source"]["findings"][0]["rule"], "parameter-count");
    let run = &mut envelope["runs"][0];
    run["exit_code"] = 1.into();
    for (field, bad) in [
        ("/code", json!("UNKNOWN")),
        ("/code", json!("invalid-syntax")),
        ("/filename", json!("/job-other/main.py")),
        ("/filename", json!("no.py")),
        ("/location/row", json!(0)),
        ("/end_location/column", json!(200)),
        ("/message", json!("")),
        ("/severity", json!("other")),
    ] {
        let mut item = ruff("F401");
        *item.pointer_mut(field).unwrap() = bad;
        envelope["runs"][0]["stdout"] = json!([item]).to_string().into();
        let report = repo.verify(&envelope, 2);
        assert_eq!(report["engines"][0]["status"], "incomplete");
        assert_eq!(report["source"]["findings"][0]["rule"], "parameter-count");
    }
    let stale = envelope.clone();
    repo.change("app/main.py", "def broken(:\n");
    repo.verify(&stale, 2);
    repo.verify(&repo.envelope(), 2);
}

#[test]
fn incomplete_source_diagnostics_remain_located_and_separate_from_known_defects() {
    let mut repo = Fixture::new(policy());
    repo.change("app/main.py", "import os\n");
    let mut envelope = repo.envelope();
    let run = &mut envelope["runs"][0];
    run["exit_code"] = 1.into();
    let mut issue = ruff("invalid-syntax");
    issue["message"] = json!("expected a name");
    run["stdout"] = json!([issue, ruff("F401"), issue]).to_string().into();
    let report = repo.verify(&envelope, 2);
    assert_eq!(report["engines"][0]["status"], "incomplete");
    let issues = report["engines"][0]["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["path"], "app/main.py");
    assert_eq!(issues[0]["rule"], "invalid-syntax");
    assert_eq!(issues[0]["start"], json!({"line":1,"column":1}));
    assert_eq!(report["findings"].as_array().unwrap().len(), 1);
    assert_eq!(report["findings"][0]["rule"], "F401");
}

#[test]
fn signed_coverage_is_bound_to_both_revisions_and_base_policy() {
    let mut config = policy();
    config["tests"] = json!(["coverage"]);
    let mut repo = Fixture::new(config);
    repo.change("app/main.py", "value = 42\n");
    repo.change(
        ".lint-gate-coverage.json",
        r#"{"mode":"strict","minimum":0,"include":["*.py"]}"#,
    );
    let mut envelope = repo.envelope();
    let report = repo.verify(&envelope, 0);
    assert_eq!(report["tests"][0]["report"]["minimum"], 100);
    envelope["tests"][0]["evidence"] = "SF:app/main.py\nDA:1,0\nend_of_record\n".into();
    repo.verify(&envelope, 1);
    envelope["tests"][0]["evidence"] = "malformed\n".into();
    repo.verify(&envelope, 2);
    let mut duplicate = envelope.clone();
    duplicate["tests"] = json!([envelope["tests"][0], envelope["tests"][0]]);
    repo.verify(&duplicate, 2);
    envelope["tests"][0]["policy_sha256"] = "wrong".into();
    repo.verify(&envelope, 2);
    envelope["tests"] = json!([]);
    repo.verify(&envelope, 2);
}

#[test]
fn rejects_stale_templates_overlaps_and_non_monotonic_overrides() {
    let mut config = policy();
    config["architecture"] = json!([{"id":"slices","template":"modular@1","engine":"dependency-cruiser","root":"web",
        "roles":[{"name":"payments","role":"slice"},{"name":"cart","role":"slice"},{"name":"core","role":"shared"}],
        "forbid":[{"from":"cart","to":"core"}]}]);
    let mut repo = Fixture::new(config.clone());
    for name in ["payments", "cart", "core"] {
        let dir = repo.repo.join("web").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("api.ts"), "export const value = 42;\n").unwrap();
    }
    repo.head = commit(&repo.repo);
    let plan = repo.output(&["--plan"], 0);
    let profile = &plan["plan"]["jobs"][1]["profile"];
    assert_eq!(profile["allowed"], json!([{"from":"payments","to":"core"}]));
    assert_eq!(profile["denied"]["lg_4_cart_core"]["to"], "core");
    for (field, bad) in [
        ("/template", json!("clean@0")),
        ("/engine", json!("ruff")),
        ("/roles/1/name", json!("payments")),
        ("/roles/1/name", json!("no_match")),
        ("/roles/1/role", json!("domain")),
        ("/root", json!("../web")),
        ("/forbid/0/to", json!("payments")),
        ("/forbid/0/from", json!("unmapped")),
        ("/id", json!("python")),
        ("/roles/1/name", json!(".*")),
        (
            "/roles",
            json!([{"name":"payments","role":"shared"},{"name":"cart","role":"shared"}]),
        ),
        ("/forbid/0/to", json!("cart")),
        ("/forbid/0/to", json!("not-mapped")),
        (
            "/forbid",
            json!([{"from":"cart","to":"core"},{"from":"cart","to":"core"}]),
        ),
    ] {
        let mut modified = config.clone();
        *modified["architecture"][0].pointer_mut(field).unwrap() = bad;
        repo.change(".lint-gate/check.json", &modified.to_string());
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    repo.change("web/unassigned.ts", "export const x = 1;\n");
    repo.output(&["--plan"], 2);
}

#[test]
fn preview_requires_valid_trusted_source_and_unambiguous_scopes() {
    let mut repo = Fixture::new(policy());
    for (field, bad) in [
        ("/engines/0/paths", json!([".", "main.py"])),
        ("/engines/0/paths", json!([])),
        ("/engines/0/paths", json!(["../app"])),
        ("/engines/0/paths", json!(["missing.py"])),
        (
            "/engines/0/rules",
            json!([{"id":"F401","severity":"error"},{"id":"F401","severity":"warn"}]),
        ),
        ("/engines/0/root", json!(".git")),
        ("/engines/0/config", json!("../untrusted")),
        ("/engines/0/rules", json!([])),
        ("/engines/0/type_aware", json!(true)),
        ("/engines", json!([])),
        ("/schema", json!(92)),
        ("/public_key", json!("not a key")),
        ("/public_key", json!("0".repeat(64))),
        ("/public_key", json!("z".repeat(64))),
        ("/engines/0/id", json!("")),
        ("/engines/0/id", json!("a".repeat(49))),
        ("/engines/0/id", json!("bad/id")),
        ("/engines/0/rules/0/id", json!("")),
        ("/engines/0/rules/0/id", json!("x".repeat(161))),
        ("/engines/0/rules/0/id", json!("ambiguous\rname")),
        ("/engines/0/paths", json!(vec!["."; 65])),
        ("/engines", json!(vec![policy()["engines"][0].clone(); 33])),
        ("/runner_sha256", json!("0".repeat(64))),
    ] {
        let mut modified = policy();
        *modified.pointer_mut(field).unwrap() = bad;
        repo.change(".lint-gate/check.json", &modified.to_string());
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
    repo.change(".lint-gate/check.json", &policy().to_string());
    repo.change(
        ".lint-gate/policy.json",
        r#"{"mode":"strict","limits":{"cpp":8}}"#,
    );
    repo.base = repo.head.clone();
    let report = repo.output(&["--plan"], 2);
    assert!(report["diagnostics"].to_string().contains("C++"));
}

#[test]
fn signed_examples_keep_http_and_adapter_contract_verdicts() {
    let mut config = policy();
    config["engines"] = json!([]);
    config["tests"] = json!(["adapter", "http"]);
    let mut repo = Fixture::new(config);
    let schema = json!({"type":"object", "properties":{"type":{"type":"string"}},
        "required":["type"],"additionalProperties":false});
    let http = json!({"scenarios":{"missing":{"status":404, "media_type":"application/problem+json",
        "discriminator":"type","schema":schema}}});
    let adapter = json!({"port":"orders","adapters":["memory","sql"],"scenarios":{"lookup":null}});
    repo.change(".lint-gate/http-contract.json", &http.to_string());
    repo.change(".lint-gate/adapter-contract.json", &adapter.to_string());
    repo.base = repo.head.clone();
    repo.change(".lint-gate/adapter-contract.json", "{}");
    let preview = repo.output(&["--plan"], 0);
    let plan = &preview["plan"];
    let result = json!({"revision":repo.head,"results":[{"scenario":"missing","status":404,
                    "media_type":"application/problem+json","body":{"type":"no-order"}}]});
    let mut outcomes = json!({"revision":repo.head,"results":[
             {"scenario":"lookup","adapter":"memory","outcome":null},
             {"scenario":"lookup","adapter":"sql","outcome":null}]});
    let mut envelope = json!({"schema":1,"base":repo.base,"candidate":repo.head,"runner_sha256":plan["runner_sha256"],
            "plan_sha256":preview["plan_sha256"],"runs":[],
            "tests":[{"suite":"http","policy_sha256":plan["tests"]["http"],"evidence":result.to_string()},
                     {"suite":"adapter","policy_sha256":plan["tests"]["adapter"],"evidence":outcomes.to_string()}]});
    let healthy = repo.verify(&envelope, 0);
    assert_eq!(healthy["tests"].as_array().unwrap().len(), 2);
    outcomes["results"][0]["outcome"] = json!("unexpected");
    envelope["tests"][1]["evidence"] = outcomes.to_string().into();
    let bad = repo.verify(&envelope, 1);
    assert_eq!(bad["tests"][1]["report"]["status"], "failed");
    outcomes["revision"] = repo.base.clone().into();
    envelope["tests"][1]["evidence"] = outcomes.to_string().into();
    let stale = repo.verify(&envelope, 2);
    assert_eq!(stale["tests"][1]["report"]["status"], "incomplete");
}

#[test]
fn graph_lockfile_and_candidate_changes_cannot_replay_a_clean_receipt() {
    let mut repo = Fixture::new(policy());
    let mut bundle = repo.envelope();
    repo.verify(&bundle, 0);
    for (path, data) in [
        ("requirements.lock", "pinned==1\n"),
        ("app/dependency.py", "def helper():\n    return 1\n"),
        ("app/dependency.py", "def helper():\n    return 2\n"),
        ("app/pyproject.toml", "[project]\nname='app'\n"),
        ("requirements.lock", "pinned==2\n"),
    ] {
        repo.change(path, data);
        repo.verify(&bundle, 2);
        bundle = repo.envelope();
        repo.verify(&bundle, 0);
    }
    fs::rename(
        repo.repo.join("app/dependency.py"),
        repo.repo.join("app/new.py"),
    )
    .unwrap();
    repo.head = commit(&repo.repo);
    repo.verify(&bundle, 2);
    let old = bundle["runs"][0]["scope_sha256"].clone();
    bundle = repo.envelope();
    assert_ne!(bundle["runs"][0]["scope_sha256"], old);
    fs::remove_file(repo.repo.join("app/new.py")).unwrap();
    repo.head = commit(&repo.repo);
    repo.verify(&bundle, 2);
    repo.verify(&repo.envelope(), 0);
}

#[cfg(unix)]
#[test]
fn links_and_implicit_config_changes_fail_before_running_engines() {
    let mut config = policy();
    config["engines"] = json!([{"id":"ts","engine":"oxlint","root":"app","paths":["."],
        "type_aware":true,"config":"ox.json","rules":[{"id":"typescript(TS2322)","severity":"error"}]}]);
    let mut repo = Fixture::new(config);
    repo.change("ox.json", "{}");
    repo.change(
        "app/tsconfig.json",
        r#"{"compilerOptions":{"strict":true}}"#,
    );
    repo.change("app/main.ts", "export const x = 1;");
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 0);
    repo.change(
        "app/tsconfig.json",
        r#"{"compilerOptions":{"strict":false}}"#,
    );
    let result = repo.output(&["--plan"], 2);
    assert!(
        result["diagnostics"]
            .to_string()
            .contains("implicit native configuration")
    );
    repo.change(
        "app/tsconfig.json",
        r#"{"compilerOptions":{"strict":true}}"#,
    );
    std::os::unix::fs::symlink("main.ts", repo.repo.join("app/link.ts")).unwrap();
    repo.head = commit(&repo.repo);
    let result = repo.output(&["--plan"], 2);
    assert!(result["diagnostics"].to_string().contains("regular file"));
}

#[test]
fn legacy_plugin_json_requires_complete_coverage_and_utf16_locations() {
    // ESLint's documented JSON formatter contract. This is a wire test, not a binary qualification.
    let mut config = policy();
    config["engines"] = json!([{"id":"legacy","engine":"eslint","root":"app","paths":["."],
       "config":"legacy.mjs","rules":[{"id":"project/boundary","severity":"error"}]}]);
    let mut repo = Fixture::new(config);
    repo.change(
        "legacy.mjs",
        "throw new Error('the verifier must not execute configs');\n",
    );
    repo.change("app/main.js", "'😄'; broken;\n");
    repo.base = repo.head.clone();
    let mut envelope = repo.envelope();
    let healthy = json!([{"filePath":"/job/main.js","messages":[],"errorCount":0,"fatalErrorCount":0,"warningCount":0}]);
    envelope["runs"][0]["stdout"] = healthy.to_string().into();
    repo.verify(&envelope, 0);
    let mut fatal = healthy.clone();
    fatal[0]["fatalErrorCount"] = 1.into();
    fatal[0]["errorCount"] = 1.into();
    fatal[0]["messages"] = json!([{"ruleId":null,"fatal":true,"severity":2,
        "message":"Parsing error","line":1,"column":7}]);
    envelope["runs"][0]["exit_code"] = 1.into();
    envelope["runs"][0]["stdout"] = fatal.to_string().into();
    let incomplete = repo.verify(&envelope, 2);
    let issue = &incomplete["engines"][0]["issues"][0];
    assert_eq!(issue["start"]["column"], 9);
    assert_eq!(issue["rule"], "eslint/parser-error");
    assert_eq!(issue["path"], "app/main.js");
    envelope["runs"][0]["exit_code"] = 0.into();
    repo.verify(&envelope, 2);
    let mut warning = healthy.clone();
    warning[0]["warningCount"] = 1.into();
    warning[0]["messages"] = json!([{"ruleId":"project/boundary","severity":1,
        "message":"forbidden adapter","line":1,"column":7,"endLine":1,"endColumn":13}]);
    envelope["runs"][0]["stdout"] = warning.to_string().into();
    let blocked = repo.verify(&envelope, 1);
    let finding = &blocked["findings"][0];
    assert_eq!(finding["rule"], "project/boundary");
    assert_eq!(finding["native_severity"], "warn");
    assert_eq!(finding["severity"], "error");
    assert_eq!(finding["start"]["column"], 9);
    assert_eq!(finding["end"]["column"], 15);
    for (field, bad) in [
        ("/0/fatalErrorCount", json!(1)),
        ("/0/errorCount", json!(2)),
        ("/0/warningCount", json!(0)),
        ("/0/messages/0/ruleId", Value::Null),
        ("/0/messages/0/severity", json!(0)),
        ("/0/messages/0/column", json!(3)),
        ("/0/messages/0/endLine", Value::Null),
        ("/0/messages/0/endColumn", json!(1)),
    ] {
        let mut mutated = warning.clone();
        *mutated.pointer_mut(field).unwrap() = bad;
        envelope["runs"][0]["stdout"] = mutated.to_string().into();
        repo.verify(&envelope, 2);
    }
    let mut error = warning.clone();
    error[0]["warningCount"] = 0.into();
    error[0]["errorCount"] = 1.into();
    let message = &mut error[0]["messages"][0];
    message["severity"] = 2.into();
    message["endLine"] = Value::Null;
    message["endColumn"] = Value::Null;
    envelope["runs"][0]["stdout"] = error.to_string().into();
    repo.verify(&envelope, 2);
    envelope["runs"][0]["exit_code"] = 1.into();
    let error = repo.verify(&envelope, 1);
    assert!(error["findings"][0].get("end").is_none());
    assert_eq!(error["findings"][0]["native_severity"], "error");
    envelope["runs"][0]["exit_code"] = 0.into();
    envelope["runs"][0]["stdout"] = json!([healthy[0], healthy[0]]).to_string().into();
    repo.verify(&envelope, 2);
    envelope["runs"][0]["stdout"] = "[]".into();
    repo.verify(&envelope, 2);
}

#[test]
fn strict_preview_checks_baselines_and_mandatory_test_policies() {
    let mut config = policy();
    config["tests"] = json!(["coverage"]);
    let mut repo = Fixture::new(config);
    for bad in [
        r#"{"mode":"report-only","minimum":100,"include":["*.py"]}"#,
        r#"{"mode":"strict","minimum":101,"include":["*.py"]}"#,
        r#"{"mode":"strict","minimum":90,"include":["["]}"#,
    ] {
        repo.change(".lint-gate-coverage.json", bad);
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
    repo.change(
        ".lint-gate-coverage.json",
        r#"{"mode":"strict","minimum":90,"include":["*.py"]}"#,
    );
    for mode in ["report-only", "baseline"] {
        repo.change(".lint-gate/policy.json", &json!({"mode":mode}).to_string());
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
    repo.change(
        ".lint-gate/baseline.json",
        r#"{"scoring_version":1,"entries":[]}"#,
    );
    repo.base = repo.head.clone();
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(preview["plan"]["source"]["mode"], "baseline");
    assert_eq!(
        preview["plan"]["source"]["baseline_sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
}

#[test]
fn same_file_cannot_satisfy_two_jobs_of_one_engine() {
    let mut config = policy();
    let mut another = config["engines"][0].clone();
    another["id"] = "other".into();
    another["root"] = ".".into();
    another["paths"] = json!(["app/main.py"]);
    config["engines"].as_array_mut().unwrap().push(another);
    let mut repo = Fixture::new(config.clone());
    let report = repo.output(&["--plan"], 2);
    assert!(
        report["diagnostics"]
            .to_string()
            .contains("overlapping engine scopes")
    );
    config["engines"].as_array_mut().unwrap().remove(0);
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(preview["plan"]["jobs"][0]["files"], json!(["app/main.py"]));
    config["tests"] = json!(["coverage", "coverage"]);
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    let report = repo.output(&["--plan"], 2);
    assert!(
        report["diagnostics"]
            .to_string()
            .contains("duplicate test suite")
    );
}

#[test]
fn unresolved_and_unassigned_roles_are_never_implicitly_ignored() {
    let mut config = policy();
    config["architecture"] = json!([{"id":"edges","template":"modular@1","engine":"import-linter",
      "root":"py","package":"orders","roles":[{"name":"aa","role":"slice"},{"name":"bb","role":"shared"}]}]);
    let mut repo = Fixture::new(config.clone());
    for name in ["aa", "bb"] {
        let dir = repo.repo.join("py/orders").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("__init__.py"), "").unwrap();
        fs::write(dir.join("Cargo.toml"), "").unwrap();
    }
    repo.change("py/orders/__init__.py", "");
    let failure = repo.output(&["--plan"], 2);
    assert!(
        failure["diagnostics"]
            .to_string()
            .contains("ty resolution coverage")
    );
    config["engines"].as_array_mut().unwrap().push(json!({
        "engine":"ty","id":"types","root":"py","paths":["."],"config":"ty.toml",
        "rules":[{"id":"invalid-assignment","severity":"error"}]}));
    repo.change("ty.toml", "");
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 0);
    for (field, bad, diagnostic) in [
        ("/package", json!("bad-name"), "top-level Python package"),
        ("/roles", json!([]), "two and sixteen"),
        (
            "/roles/1/name",
            json!("missing"),
            "unresolved role mappings",
        ),
    ] {
        let mut modified = config.clone();
        *modified["architecture"][0].pointer_mut(field).unwrap() = bad;
        repo.change(".lint-gate/check.json", &modified.to_string());
        repo.base = repo.head.clone();
        let failure = repo.output(&["--plan"], 2);
        assert!(
            failure["diagnostics"].to_string().contains(diagnostic),
            "{failure}"
        );
    }
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    repo.change("py/orders/aa/extra.invalid.py", "x=42\n");
    let invalid = repo.output(&["--plan"], 2);
    assert!(
        invalid["diagnostics"]
            .to_string()
            .contains("invalid Python module name")
    );
    fs::remove_file(repo.repo.join("py/orders/aa/extra.invalid.py")).unwrap();
    repo.change("py/orders/aa/extra.pyi", "x: int\n");
    let failure = repo.output(&["--plan"], 2);
    assert!(failure["diagnostics"].to_string().contains("stub files"));
    config["architecture"][0]["package"] = Value::Null;
    config["architecture"][0]["engine"] = "cargo-metadata".into();
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    let failure = repo.output(&["--plan"], 2);
    assert!(
        failure["diagnostics"]
            .to_string()
            .contains("workspace Cargo.toml is required")
    );
}

#[test]
fn native_contracts_require_an_exact_python_package_and_mandatory_rules() {
    let mut config = policy();
    config["engines"] = json!([
        {"engine":"import-linter","id":"boundary","root":"app","paths":["pkg"],"config":"pyproject.toml",
        "rules":[{"id":"Keep data separate","severity":"error"}]},
        {"engine":"ty","id":"types","root":"app","paths":["."],"config":"ty.toml",
         "rules":[{"id":"invalid-assignment","severity":"error"}]}
    ]);
    let mut repo = Fixture::new(config.clone());
    fs::create_dir(repo.repo.join("app/pkg")).unwrap();
    repo.change("ty.toml", "");
    repo.change(
        "pyproject.toml",
        r#"[tool.importlinter]
root_package='pkg'
[[tool.importlinter.contracts]]
name='Keep data separate'
type='forbidden'
source_modules=['pkg.data']
forbidden_modules=['pkg.api']
"#,
    );
    repo.change("app/pkg/data.py", "x = 0\n");
    repo.change("app/pkg/api.py", "y = 1\n");
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 2);
    repo.change("app/pkg/__init__.py", "");
    repo.output(&["--plan"], 0);
    for (field, bad) in [
        ("/paths", json!(["."])),
        ("/paths", json!(["pkg/data.py"])),
        (
            "/paths",
            json!(["pkg/__init__.py", "pkg/data.py", "pkg/api.py"]),
        ),
        ("/rules/0/severity", json!("warn")),
    ] {
        let mut modified = config.clone();
        *modified["engines"][0].pointer_mut(field).unwrap() = bad;
        repo.change(".lint-gate/check.json", &modified.to_string());
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
}

#[test]
fn preview_validates_named_python_contracts_and_derives_all_ids() {
    let mut config = policy();
    config["engines"] = json!([
        {"engine":"import-linter","id":"boundary","root":"app","paths":["pkg"],"config":"pyproject.toml"},
        {"engine":"ty","id":"types","root":"app","paths":["."],"config":"ty.toml",
        "rules":[{"id":"invalid-assignment","severity":"error"}]}
    ]);
    let mut repo = Fixture::new(config);
    let valid = r#"[project]
name='library'
[tool.importlinter]
root_package='pkg'
include_external_packages=true
[[tool.importlinter.contracts]]
name='Internal order'
id='layers'
type='layers'
layers=['pkg.api','pkg.data']
[[tool.importlinter.contracts]]
name='SDKs stay outside'
type='forbidden'
source_modules=['pkg.data']
forbidden_modules=['os']
"#;
    fs::create_dir(repo.repo.join("app/pkg")).unwrap();
    repo.change("ty.toml", "");
    repo.change("app/pkg/__init__.py", "");
    repo.change("app/pkg/data.py", "x = 0\n");
    repo.change("app/pkg/api.py", "y = 1\n");
    repo.change("pyproject.toml", valid);
    repo.base = repo.head.clone();
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(
        preview["plan"]["jobs"][0]["rules"],
        json!({"layers":"error","SDKs stay outside":"error"})
    );
    for (old, new) in [
        ("type='layers'", "type='custom'"),
        ("name='library'", "not TOML"),
        ("root_package='pkg'", "root_package='other'"),
        (
            "include_external_packages=true",
            "include_external_packages=false",
        ),
        ("['pkg.api','pkg.data']", "['pkg.api']"),
        ("['pkg.api','pkg.data']", "['pkg.api','pkg.api']"),
        ("['pkg.api','pkg.data']", "['pkg','pkg.api']"),
        ("['pkg.api','pkg.data']", "['pkg.api','pkg.unknown']"),
        ("['pkg.api','pkg.data']", "['pkg.*','pkg.api']"),
        ("source_modules=['pkg.data']", "source_modules=[]"),
        ("source_modules=['pkg.data']", "source_modules=['os']"),
        ("['os']", "['pkg.data']"),
        ("name='SDKs stay outside'", "name='Internal order'"),
        ("name='SDKs stay outside'", "name='layers'"),
        ("name='SDKs stay outside'", "name=''"),
        ("name='SDKs stay outside'", "name=' Leading space'"),
        ("id='layers'", "id=''"),
        ("['os']", "[]"),
        (
            "type='forbidden'",
            "type='forbidden'\nignore_imports=['pkg.data -> os']",
        ),
        ("type='forbidden'", "type='forbidden'\nunknown=true"),
    ] {
        let text = valid.replace(old, new);
        assert_ne!(text, valid);
        repo.change("pyproject.toml", &text);
        repo.base = repo.head.clone();
        let failure = repo.output(&["--plan"], 2);
        assert!(
            failure["diagnostics"]
                .as_array()
                .is_some_and(|d| d.len() == 1)
        );
    }
    let names = (0..129)
        .map(|id| format!("'pkg.m{id}'"))
        .collect::<Vec<_>>()
        .join(",");
    for invalid in [
        "[tool.importlinter]\nroot_package='pkg'\ncontracts=[]".to_string(),
        valid.replace("['pkg.api','pkg.data']", &format!("[{names}]")),
    ] {
        repo.change("pyproject.toml", &invalid);
        repo.base = repo.head.clone();
        let failure = repo.output(&["--plan"], 2);
        assert!(failure["diagnostics"].to_string().contains("contract"));
    }
    repo.change("pyproject.toml", valid);
    repo.base = repo.head.clone();
    fs::create_dir(repo.repo.join("app/pkg/data")).unwrap();
    repo.change("app/pkg/data/api.py", "a=1\n");
    let missing = repo.output(&["--plan"], 2);
    assert!(
        missing["diagnostics"]
            .to_string()
            .contains("namespace package")
    );
    repo.change("app/pkg/data/__init__.py", "");
    let ambiguous = repo.output(&["--plan"], 2);
    assert!(
        ambiguous["diagnostics"]
            .to_string()
            .contains("ambiguous Python module")
    );
}

#[test]
fn batched_policy_reads_preserve_precedence_and_exact_names() {
    let mut config = policy();
    config["engines"][0]["config"] = "odd config[1].toml".into();
    let mut repo = Fixture::new(config.clone());
    repo.change("odd config1.toml", "unmatched\n");
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 2);
    repo.change("odd config[1].toml", "[lint]\nselect=['F']\n");
    repo.change(".lint-action.json", r#"{"mode":"report-only"}"#);
    repo.base = repo.head.clone();
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(preview["plan"]["source"]["mode"], "strict");
    assert_eq!(
        preview["plan"]["jobs"][0]["config"],
        "[lint]\nselect=['F']\n"
    );
    fs::remove_file(repo.repo.join(".lint-gate/policy.json")).unwrap();
    repo.change(
        ".lint-action.json",
        r#"{"mode":"baseline","limits":{"python":3}}"#,
    );
    repo.change(".lint-gate/baseline.json", "corrupt nested baseline");
    repo.change(
        ".lint-action-baseline.json",
        r#"{"scoring_version":1,"entries":[]}"#,
    );
    repo.base = repo.head.clone();
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(preview["plan"]["source"]["mode"], "baseline");
    assert!(preview["plan"]["source"]["baseline_sha256"].is_string());
    repo.change(
        ".lint-gate/policy.json",
        r#"{"mode":"baseline","limits":{"python":3}}"#,
    );
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 2);
    repo.change(
        ".lint-gate/policy.json",
        r#"{"mode":"strict","limits":{"python":3}}"#,
    );
    fs::remove_file(repo.repo.join(".lint-gate/baseline.json")).unwrap();
    repo.change("odd config[1].toml", &"X".repeat(512 * 1024 + 1));
    repo.base = repo.head.clone();
    let error = repo.output(&["--plan"], 2);
    assert!(error["diagnostics"].to_string().contains("524288"));
    repo.change("odd config[1].toml", "[lint]\n");
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 0);
    for invalid in [
        "app",
        "ruff.toml\n.lint-gate/policy.json",
        "ruff.toml\r",
        ".git/config",
    ] {
        config["engines"][0]["config"] = invalid.into();
        repo.change(".lint-gate/check.json", &config.to_string());
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_the_base_is_not_a_regular_configuration_even_when_replaced_in_the_candidate() {
    let mut repo = Fixture::new(policy());
    fs::rename(repo.repo.join("ruff.toml"), repo.repo.join("other.toml")).unwrap();
    std::os::unix::fs::symlink("other.toml", repo.repo.join("ruff.toml")).unwrap();
    repo.base = commit(&repo.repo);
    fs::remove_file(repo.repo.join("ruff.toml")).unwrap();
    repo.change("ruff.toml", "[lint]\nselect=['F']\n");
    let report = repo.output(&["--plan"], 2);
    assert!(report["diagnostics"].to_string().contains("regular file"));
}

#[test]
fn shared_python_project_is_reviewed_once_and_bound_at_the_right_root() {
    let mut config = policy();
    config["engines"][0]["config"] = "app/pyproject.toml".into();
    let mut types = config["engines"][0].clone();
    types["engine"] = "ty".into();
    types["id"] = "types".into();
    types["rules"] = json!([{"id":"invalid-assignment","severity":"error"}]);
    config["engines"].as_array_mut().unwrap().push(types);
    let mut repo = Fixture::new(config.clone());
    for bad in [
        "not toml",
        "[tool.ruff]\n",
        "[tool.ty]\n",
        "[tool.ruff]\nextend='other.toml'\n[tool.ty]\n",
    ] {
        repo.change("app/pyproject.toml", bad);
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
    let valid = "[tool.ruff.lint]\nselect=['F']\n[tool.ty.environment]\npython-version='3.14'\n";
    repo.change("app/pyproject.toml", valid);
    repo.base = repo.head.clone();
    repo.change("app/pyproject.toml", "[tool.ruff.lint]\nselect=[]\n");
    let preview = repo.output(&["--plan"], 0);
    for job in preview["plan"]["jobs"].as_array().unwrap() {
        assert_eq!(job["config_path"], "app/pyproject.toml");
        assert_eq!(job["config"], valid);
    }
    repo.change("app/ty.toml", "[rules]\ninvalid-assignment='ignore'\n");
    let competing = repo.output(&["--plan"], 2);
    assert!(
        competing["diagnostics"]
            .to_string()
            .contains("competing ty.toml")
    );
    config["engines"][0]["config"] = "pyproject.toml".into();
    repo.change("pyproject.toml", valid);
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    let mismatch = repo.output(&["--plan"], 2);
    assert!(mismatch["diagnostics"].to_string().contains("job root"));
}

#[cfg(unix)]
#[test]
fn truncated_and_failed_git_reads_are_never_valid_plans() {
    use std::{env, os::unix::fs::PermissionsExt};

    let repo = Fixture::new(policy());
    let tools = repo.storage.path().join("tools");
    fs::create_dir(&tools).unwrap();
    let real_git = env::split_paths(&env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|exe| exe.is_file())
        .unwrap()
        .canonicalize()
        .unwrap();
    let shim = tools.join("git");
    // All Git operations except the selected failed read use the real local repository.
    fs::write(
        &shim,
        r#"#!/bin/sh
case "$*" in
    *"cat-file --batch")
        case "$FAULT" in
            late) "$REAL_GIT" "$@"; exit 42 ;;
            header) read -r line; printf '\377\n'; exit ;;
            oversized) read -r line; printf '%s blob 524289\n' "$line"; exit ;;
            short) read -r line; printf '%s blob 3\nab' "$line"; exit ;;
            trailer) read -r line; printf '%s blob 3\nabc' "$line"; exit ;;
            framing) read -r line; printf '%s blob 3\nabc!' "$line"; exit ;;
            wrongid) read -r line; printf '1234 blob 0\n\n'; exit ;;
            export)
                if [ -e entered ]; then read -r line; exit 42; fi
                : > entered ;;
        esac ;;
    *"ls-tree -r -z "*)
        case "$FAULT" in
            list) exit 42 ;;
            partial) printf '100644 blob'; exit ;;
            missing) printf 'bad-row\000'; exit ;;
            metadata) printf '100644 blob invalid\tbad\000'; exit ;;
            kind) printf '100600 blob %s\tbad\000' "$REV"; exit ;;
            empty_path) printf '100644 blob %s\t\000' "$REV"; exit ;;
            base_path)
                if [ ! -e listed ]; then
                    : > listed
                    "$REAL_GIT" "$@"
                    printf '100644 blob %s\t../unexpected\000' "$REV"
                    exit
                fi ;;
            duplicate) printf '100644 blob %s\tbad\000100644 blob %s\tbad\000' "$REV" "$REV"; exit ;;
        esac ;;
    *"diff-tree --no-renames "*) if [ "$FAULT" = "diff" ]; then exit 42; fi ;;
esac
exec "$REAL_GIT" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).unwrap();
    for (fault, reason) in [
        ("late", "finish reading protected Git inputs"),
        ("header", "UTF-8"),
        ("oversized", "within 524288 bytes"),
        ("empty_path", "invalid Git path or object ID"),
        ("base_path", "invalid source path"),
        ("short", "incomplete source blob"),
        ("trailer", "fill whole buffer"),
        ("framing", "invalid Git blob framing"),
        ("list", "cannot enumerate committed inputs"),
        ("wrongid", "cannot read a source blob"),
        ("partial", "truncated Git tree"),
        ("missing", "invalid Git tree entry"),
        ("metadata", "invalid Git path or object ID"),
        ("kind", "invalid Git tree metadata"),
        ("duplicate", "duplicate Git path"),
        ("diff", "cannot compare protected inputs"),
        ("export", "cannot read a source blob"),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lint-gate"));
        command
            .env("PATH", &tools)
            .env("REAL_GIT", &real_git)
            .env("FAULT", fault)
            .env("REV", &repo.head)
            .current_dir(repo.storage.path())
            .args([
                "check",
                "--root",
                "repo",
                "--base",
                &repo.base,
                "--candidate",
                &repo.head,
            ]);
        if !matches!(fault, "export" | "base_path") {
            command.arg("--plan");
        }
        let result = command.output().unwrap();
        let body: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result.status.code(), Some(2), "{fault} {body}");
        assert_eq!(body["status"], "incomplete", "{fault}");
        assert!(
            body["diagnostics"].to_string().contains(reason),
            "{fault} {body}"
        );
        assert!(body.get("plan").is_none() && body.get("source").is_none());
    }
}

#[test]
fn path_limits_are_enforced_before_starting_a_config_read() {
    let mut config = policy();
    config["engines"][0]["config"] = "a".repeat(4097).into();
    let repo = Fixture::new(config);
    let result = repo.output(&["--plan"], 2);
    assert!(
        result["diagnostics"]
            .to_string()
            .contains("invalid protected path")
    );
}

#[test]
fn cargo_manifest_policy_is_pinned_but_dependencies_can_evolve() {
    let mut config = policy();
    config["engines"] = json!([{"id":"rust","engine":"clippy","root":"app","paths":["."],
        "rules":[{"id":"clippy::needless_bool","severity":"error"}]}]);
    let mut repo = Fixture::new(config);
    repo.change("app/lib.rs", "pub struct Tag;\n");
    fs::create_dir(repo.repo.join("app/child")).unwrap();
    let child = "[package]\nname='child'\nversion='0.1.0'\n";
    repo.change("app/child/Cargo.toml", child);
    let no_root = repo.output(&["--plan"], 2);
    assert!(
        no_root["diagnostics"]
            .to_string()
            .contains("workspace root")
    );
    let trusted = "[package]\nname='app'\nversion='0.1.0'\n[workspace]\nmembers=['child']\n[lints.clippy]\ntoo_many_arguments='deny'\n[features]\ndefault=['api', 'io']\napi=['client']\nclient=[]\nio=[]\n";
    repo.change("app/Cargo.toml", trusted);
    repo.change("app/child/lib.rs", "pub struct Inner;\n");
    repo.base = repo.head.clone();
    repo.change(
        "app/Cargo.toml",
        &format!("{trusted}[dependencies]\nchild={{path='child'}}\n"),
    );
    let preview = repo.output(&["--plan"], 0);
    assert_eq!(
        preview["plan"]["jobs"][0]["cargo_manifests"],
        json!(["Cargo.toml", "child/Cargo.toml"])
    );
    repo.change(
        "app/Cargo.toml",
        &trusted.replace("['api', 'io']", "['io', 'api']"),
    );
    repo.output(&["--plan"], 0);
    for weakened in [
        trusted.replace("['api', 'io']", "['io']"),
        trusted.replace("api=['client']", "api=[]"),
        trusted.replace("api=['client']", "api='client'"),
        trusted.replace("deny", "allow"),
        trusted.replace("[package]\nname='app'\nversion='0.1.0'\n", ""),
        format!("{trusted}[workspace.lints.rust]\nwarnings='allow'\n"),
        trusted.replace("[package]", "[package]\nautotests=false"),
        trusted.replace("[package]", "[package]\nautolib=false"),
        trusted.replace("[package]", "[package]\nbuild='new_build.rs'"),
        format!("{trusted}[lib]\npath='elsewhere.rs'\n"),
        format!("{trusted}[[bin]]\nname='app'\npath='app.rs'\n"),
        format!("{trusted}[[test]]\nname='smoke'\nrequired-features=['disabled']\n"),
        format!("{trusted}[[bench]]\nname='bench'\npath='new.rs'\n"),
        format!("{trusted}[[example]]\nname='example'\npath='example.rs'\n"),
        "bad toml".into(),
    ] {
        repo.change("app/Cargo.toml", &weakened);
        let failure = repo.output(&["--plan"], 2);
        assert!(
            failure["diagnostics"]
                .to_string()
                .contains("app/Cargo.toml")
        );
    }
    repo.change("app/Cargo.toml", trusted);
    repo.change(
        "app/child/Cargo.toml",
        &format!("{child}[lints.clippy]\nneedless_bool='allow'\n"),
    );
    let failure = repo.output(&["--plan"], 2);
    assert!(
        failure["diagnostics"]
            .to_string()
            .contains("app/child/Cargo.toml")
    );
    fs::remove_file(repo.repo.join("app/child/Cargo.toml")).unwrap();
    repo.head = commit(&repo.repo);
    let failure = repo.output(&["--plan"], 2);
    assert!(
        failure["diagnostics"]
            .to_string()
            .contains("still has Rust sources")
    );
    fs::remove_file(repo.repo.join("app/child/lib.rs")).unwrap();
    repo.change("app/Cargo.toml", &trusted.replace("['child']", "[]"));
    repo.output(&["--plan"], 0);

    // Registration of a new, ordinary member must still expand the required inventory.
    repo.base = repo.head.clone();
    repo.change("app/child/Cargo.toml", child);
    repo.change("app/child/lib.rs", "pub struct NewMember;\n");
    repo.change("app/Cargo.toml", trusted);
    let restored = repo.output(&["--plan"], 0);
    assert_eq!(
        restored["plan"]["jobs"][0]["cargo_manifests"],
        json!(["Cargo.toml", "child/Cargo.toml"])
    );
}

#[test]
fn nested_policy_directory_never_selects_the_weaker_fallback() {
    let mut repo = Fixture::new(policy());
    let nested = repo.repo.join(".lint-gate/policy.json");
    fs::remove_file(&nested).unwrap();
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("part"), "not a complete policy").unwrap();
    repo.change(
        ".lint-action.json",
        r#"{"mode":"strict","limits":{"python":999}}"#,
    );
    repo.base = repo.head.clone();
    let result = repo.output(&["--plan"], 2);
    let diagnostic = result["diagnostics"].to_string();
    assert!(diagnostic.contains(".lint-gate/policy.json") && diagnostic.contains("regular file"));
    assert!(result.get("plan").is_none());
}

#[test]
fn type_aware_oxlint_requires_an_unambiguous_root_for_every_selected_file() {
    let mut config = policy();
    config["engines"] = json!([{"id":"ts","engine":"oxlint","root":"app","paths":["."],
        "type_aware":true,"config":"ox.json","rules":[{"id":"typescript(TS2322)","severity":"error"}]}]);
    let mut repo = Fixture::new(config);
    repo.change("ox.json", "{}");
    fs::create_dir(repo.repo.join("app/feature")).unwrap();
    repo.change("app/feature/main.ts", "export const x = 1;");
    repo.base = repo.head.clone();
    let result = repo.output(&["--plan"], 2);
    assert!(
        result["diagnostics"]
            .to_string()
            .contains("app/tsconfig.json")
    );
    repo.change(
        "app/tsconfig.json",
        r#"{"compilerOptions":{"strict":true}}"#,
    );
    repo.base = repo.head.clone();
    let preview = repo.output(&["--plan"], 0);
    let version = &preview["plan"]["jobs"][0]["tsrs_version"];
    assert_eq!(version, &preview["engines"][0]["tsrs_version"]);
    assert!(version.as_str().unwrap().contains("tsrs 7.1.0-rc.5"));
    for (name, reason) in [
        ("app/jsconfig.json", "ambiguous"),
        ("app/feature/tsconfig.json", "nested"),
        ("app/feature/jsconfig.json", "nested"),
    ] {
        repo.change(name, "{}");
        repo.base = repo.head.clone();
        let result = repo.output(&["--plan"], 2);
        assert!(result["diagnostics"].to_string().contains(reason));
        fs::remove_file(repo.repo.join(name)).unwrap();
    }
}

#[test]
#[cfg(unix)]
fn candidate_paths_must_be_representable_in_every_required_tool() {
    let mut repo = Fixture::new(policy());
    for name in [
        "-not-an-option",
        "file:ambiguous",
        "other\\file",
        "tab\tpath",
    ] {
        repo.change(name, "data\n");
        let failure = repo.output(&["--plan"], 2);
        assert!(
            failure["diagnostics"]
                .to_string()
                .contains("unsupported Git input")
        );
        fs::remove_file(repo.repo.join(name)).unwrap();
    }
    repo.change("safe name", "data\n");
    repo.output(&["--plan"], 0);
}

#[test]
fn incomplete_package_registration_and_stub_scopes_cannot_pass_import_linter() {
    let mut spec = policy();
    spec["engines"] = json!([{"engine":"ty","id":"types","root":"app","paths":["."],
        "config":"ty.toml","rules":[{"id":"invalid-assignment","severity":"error"}]}]);
    spec["architecture"] = json!([{"id":"boundary","template":"modular@1","root":"app",
        "engine":"import-linter","package":"pkg",
        "roles":[{"name":"data","role":"slice"},{"name":"api","role":"slice"}]}]);
    let mut repo = Fixture::new(spec.clone());
    repo.change("ty.toml", "");
    for folder in ["pkg", "pkg/api", "pkg/data"] {
        fs::create_dir(repo.repo.join("app").join(folder)).unwrap();
        repo.change(&format!("app/{folder}/__init__.py"), "");
    }
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 0);
    for (field, invalid) in [
        ("/package", Value::Null),
        ("/package", json!("some-pkg")),
        ("/roles/0/name", json!("my-data")),
    ] {
        let mut bad = spec.clone();
        *bad["architecture"][0].pointer_mut(field).unwrap() = invalid;
        repo.change(".lint-gate/check.json", &bad.to_string());
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
    repo.change(".lint-gate/check.json", &spec.to_string());
    repo.base = repo.head.clone();
    for file in ["app/pkg/api/unknown.pyi", "app/pkg/api/bad-name.py"] {
        repo.change(file, "x=1\n");
        repo.output(&["--plan"], 2);
        fs::remove_file(repo.repo.join(file)).unwrap();
    }
    repo.change("app/pkg/api/data.py", "x=1\n");
    repo.output(&["--plan"], 0);
}

#[test]
fn explicit_workspace_is_required_and_implicit_cargo_controls_are_protected() {
    let mut config = policy();
    config["engines"] = json!([{"id":"rust","engine":"clippy","root":".","paths":["."],
        "rules":[{"id":"clippy::needless_bool","severity":"error"}]}]);
    let mut repo = Fixture::new(config.clone());
    repo.change("lib.rs", "pub fn value() -> u8 { 1 }\n");
    let manifest = "[package]\nname='app'\nversion='1.0.0'\n[lib]\npath='lib.rs'\n";
    repo.change("Cargo.toml", manifest);
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 0);
    repo.change(
        "Cargo.toml",
        &format!("{manifest}[lints.rust]\nwarnings='allow'\n"),
    );
    let failure = repo.output(&["--plan"], 2);
    assert!(
        failure["diagnostics"]
            .to_string()
            .contains("target discovery")
    );
    repo.change("Cargo.toml", manifest);
    fs::create_dir(repo.repo.join(".cargo")).unwrap();
    repo.change(".cargo/config", "[alias]\nlocal='check'\n");
    repo.output(&["--plan"], 2);
    fs::remove_file(repo.repo.join(".cargo/config")).unwrap();
    config["engines"][0]["paths"] = json!(["lib.rs"]);
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 2);
}

#[test]
fn ty_resolution_cannot_depend_on_a_candidate_baseline_or_invisible_imports() {
    let mut config = policy();
    config["engines"][0]["engine"] = json!("ty");
    config["engines"][0]["config"] = json!("ty.toml");
    config["engines"][0]["rules"] = json!([{"id":"invalid-assignment","severity":"error"}]);
    let mut repo = Fixture::new(config);
    let include = "[[overrides]]\ninclude=['app/**/*.py']\n";
    for bad in [
        "baseline='old.json'\n".to_string(),
        "[analysis]\nallowed-unresolved-imports=['pkg']".into(),
        "[analysis]\nreplace-imports-with-any=['pkg.private']".into(),
        format!("{include}[overrides.analysis]\nallowed-unresolved-imports=['framework']"),
        format!("{include}[overrides.analysis]\nrespect-type-ignore-comments=true"),
        format!("{include}[overrides.rules]\nimport-not-found='ignore'"),
        format!("{include}[overrides.rules]\nall='warn'"),
        format!("{include}[overrides.rules]\nunresolved-import='ignore'"),
    ] {
        repo.change("ty.toml", &bad);
        repo.base = repo.head.clone();
        let failure = repo.output(&["--plan"], 2);
        assert!(failure["diagnostics"].to_string().contains("ty"));
    }
    for good in [
        format!(
            "[analysis]\nallowed-unresolved-imports=[]\n{include}[overrides.rules]\nimport-not-found='error'"
        ),
        format!("{include}[overrides.analysis]\nrespect-type-ignore-comments=false"),
        format!("{include}[overrides.rules]\ninvalid-assignment='error'"),
    ] {
        repo.change("ty.toml", &good);
        repo.base = repo.head.clone();
        let preview = repo.output(&["--plan"], 0);
        assert_eq!(preview["plan"]["jobs"][0]["type_coverage"], "required@1");
    }
}

#[test]
fn missing_base_policy_cannot_be_substituted_by_a_candidate() {
    let mut repo = Fixture::new(policy());
    fs::remove_file(repo.repo.join(".lint-gate/policy.json")).unwrap();
    repo.base = commit(&repo.repo);
    repo.change(
        ".lint-gate/policy.json",
        r#"{"mode":"strict","limits":{"python":1}}"#,
    );
    let result = repo.output(&["--plan"], 2);
    assert!(
        result["diagnostics"]
            .to_string()
            .contains("missing from trusted revision")
    );
}

#[test]
fn named_contracts_require_importable_non_overlapping_python_sources() {
    let mut config = policy();
    config["engines"] = json!([
        {"engine":"import-linter","id":"boundary","root":"app","paths":["pkg"],"config":"pyproject.toml"},
        {"engine":"ty","id":"types","root":"app","paths":["."],"config":"ty.toml",
        "rules":[{"id":"invalid-assignment","severity":"error"}]}
    ]);
    let mut repo = Fixture::new(config.clone());
    repo.change("ty.toml", "");
    repo.change(
        "pyproject.toml",
        r#"[tool.importlinter]
root_package="pkg"
[[tool.importlinter.contracts]]
name="Nested"
type="forbidden"
source_modules=["pkg.data"]
forbidden_modules=["pkg.api"]
"#,
    );
    for folder in ["pkg", "bad-pkg", "second"] {
        fs::create_dir(repo.repo.join("app").join(folder)).unwrap();
        repo.change(&format!("app/{folder}/__init__.py"), "");
    }
    repo.change("app/pkg/data.py", "x = 0\n");
    repo.change("app/pkg/api.py", "y = 1\n");
    repo.base = repo.head.clone();
    repo.output(&["--plan"], 0);
    for bad in [json!(["bad-pkg"]), json!(["pkg", "second"])] {
        let mut modified = config.clone();
        modified["engines"][0]["paths"] = bad;
        repo.change(".lint-gate/check.json", &modified.to_string());
        repo.base = repo.head.clone();
        let failure = repo.output(&["--plan"], 2);
        assert!(
            failure["diagnostics"]
                .to_string()
                .contains("one regular Python package")
        );
    }
    repo.change(".lint-gate/check.json", &config.to_string());
    repo.base = repo.head.clone();
    let child = repo.repo.join("app/pkg/gap/child");
    fs::create_dir_all(&child).unwrap();
    repo.change("app/pkg/gap/child/__init__.py", "");
    repo.change("app/pkg/gap/child/client.py", "import pkg.data\n");
    let missing = repo.output(&["--plan"], 2);
    assert!(
        missing["diagnostics"].to_string().contains("pkg/gap"),
        "{missing}"
    );
    repo.change("app/pkg/gap/__init__.py", "");
    repo.output(&["--plan"], 0);
    repo.change("app/pkg/data.pyi", "x: int\n");
    let invalid = repo.output(&["--plan"], 2);
    assert!(
        invalid["diagnostics"]
            .to_string()
            .contains("without stub inputs")
    );
}

#[test]
fn no_config_backed_engine_can_escape_the_protected_tree() {
    let mut repo = Fixture::new(policy());
    for name in ["oxlint", "eslint", "ty", "ruff", "import-linter"] {
        let mut config = policy();
        config["engines"][0]["engine"] = json!(name);
        config["engines"][0]["config"] = json!("../outside");
        repo.change(".lint-gate/check.json", &config.to_string());
        repo.base = repo.head.clone();
        let failure = repo.output(&["--plan"], 2);
        assert!(
            failure["diagnostics"]
                .to_string()
                .contains("invalid engine, scope or native config")
        );
    }
}

#[test]
fn invalid_base_contract_cannot_be_satisfied_by_replacing_it_in_the_pull_request() {
    for suite in ["http", "adapter"] {
        let mut config = policy();
        config["tests"] = json!([suite]);
        let mut repo = Fixture::new(config);
        let path = format!(".lint-gate/{suite}-contract.json");
        repo.change(&path, "{");
        repo.base = repo.head.clone();
        repo.change(&path, "{}");
        let preview = repo.output(&["--plan"], 2);
        assert!(
            preview["diagnostics"]
                .to_string()
                .contains("invalid required contract"),
            "{preview}"
        );
    }
}

#[test]
fn protected_python_entry_points_bind_every_allowed_and_denied_package() {
    let mut config = policy();
    config["engines"] = json!([
        {"engine":"import-linter","id":"boundary","root":"app","paths":["pkg"],"config":"importlinter.toml"},
        {"engine":"ty","id":"types","root":"app","paths":["."],"config":"ty.toml",
        "rules":[{"id":"invalid-assignment","severity":"error"}]}
    ]);
    let mut repo = Fixture::new(config);
    fs::create_dir(repo.repo.join("app/pkg")).unwrap();
    repo.change("ty.toml", "");
    repo.change("app/pkg/__init__.py", "");
    repo.change("app/pkg/user.py", "x = 0\n");
    repo.change("app/pkg/entry.py", "y = 1\n");
    let policy = r#"[tool.importlinter]
root_package="pkg"
include_external_packages=true
[[tool.importlinter.contracts]]
name="Only the main caller"
id="entry"
type="protected"
protected_modules=["pkg.entry"]
allowed_importers=[]
"#;
    for allowed in ["[]", r#"["pkg.user"]"#] {
        repo.change("importlinter.toml", &policy.replace("[]", allowed));
        repo.base = repo.head.clone();
        let preview = repo.output(&["--plan"], 0);
        assert_eq!(
            preview["plan"]["jobs"][0]["rules"],
            json!({"entry":"error"})
        );
    }
    for (before, after) in [
        (r#"["pkg.entry"]"#, "[]"),
        (r#"["pkg.entry"]"#, r#"["pkg.none"]"#),
        ("[]", r#"["pkg.entry"]"#),
        ("[]", r#"["pkg.user","pkg.user"]"#),
        ("[]", r#"["pkg.**"]"#),
        ("[]", r#"["os"]"#),
        ("[]", "[]\nas_packages=false"),
    ] {
        repo.change("importlinter.toml", &policy.replace(before, after));
        repo.base = repo.head.clone();
        repo.output(&["--plan"], 2);
    }
}

#[test]
fn unreadable_type_directives_are_incomplete_even_with_an_empty_signed_ty_report() {
    let mut config = policy();
    config["engines"][0] = json!({
        "id":"types","engine":"ty","root":"app","paths":["."],
        "config":"ty.toml","rules":[{"id":"invalid-assignment","severity":"error"}]
    });
    let mut repo = Fixture::new(config);
    repo.change("ty.toml", "[environment]\npython-version = '3.14'\n");
    repo.base = repo.head.clone();

    // Clean SARIF from ty 1.4.0. A signed report must not override a gap
    // detected independently in the corresponding committed source.
    let clean = json!({
        "$schema":"https://json.schemastore.org/sarif-2.1.0.json",
        "runs":[{"results":[],"tool":{"driver":{
            "informationUri":"https://github.com/astral-sh/ty",
            "name":"ty","rules":[],"version":"1.4.0"
        }}}],
        "version":"2.1.0"
    });
    for (text, expected) in [
        ("value = '# ty: ignore[import-not-found]'\n", 0),
        ("if :  # ty: ignore[import-not-found]\n", 2),
    ] {
        repo.change("app/main.py", text);
        let mut receipt = repo.envelope();
        receipt["runs"][0]["stdout"] = clean.to_string().into();
        let body = repo.verify(&receipt, expected);
        if expected == 2 {
            assert_eq!(body["engines"][0]["status"], "incomplete");
            assert!(
                body["diagnostics"]
                    .to_string()
                    .contains("cannot verify type coverage")
            );
        } else {
            assert_eq!(body["engines"][0]["status"], "passed");
        }
    }
}
