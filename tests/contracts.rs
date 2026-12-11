use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}
fn run(root: &Path, command: &str, base: &str, candidate: &str, file: &Path) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .args([command, "--root"])
        .arg(root)
        .args(["--base", base, "--candidate", candidate, "--evidence"])
        .arg(file)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}
fn setup(root: &Path) -> (String, String) {
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::create_dir(root.join(".lint-gate")).unwrap();
    let schema = json!({"type":"object", "properties":{
        "type":{"type":"string"}, "status":{"type":"integer"}, "detail":{"type":"string"}
    }, "required":["type", "status"], "additionalProperties":false});
    let scenarios = json!({"validation":{"status":422,"media_type":"application/problem+json","discriminator":"type","schema":schema},
        "unexpected":{"status":500,"media_type":"application/problem+json","discriminator":"type","schema":schema}});
    fs::write(
        root.join(".lint-gate/http-contract.json"),
        json!({"scenarios":scenarios}).to_string(),
    )
    .unwrap();
    fs::write(
        root.join(".lint-gate/adapter-contract.json"),
        json!({"port":"storage", "adapters":["memory","sqlite"],
        "scenarios":{"save-read":"value", "missing":null, "repeated-save":"duplicate"}})
        .to_string(),
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    let base = git(root, &["rev-parse", "HEAD"]);
    fs::write(root.join(".lint-gate/http-contract.json"), "{}").unwrap();
    fs::write(root.join(".lint-gate/adapter-contract.json"), "{}").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "candidate"]);
    let candidate = git(root, &["rev-parse", "HEAD"]);
    let output = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/contracts/produce.py"
        ))
        .arg(&candidate)
        .arg(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (base, candidate)
}

#[test]
fn endpoint_examples_validate_and_never_echo_response() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (base, candidate) = setup(root);
    let file = root.join("http.json");
    assert_eq!(run(root, "http-contract", &base, &candidate, &file).0, 0);
    let mut evidence: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    evidence["results"][0]["body"]["status"] = json!(422.0);
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "http-contract", &base, &candidate, &file).0, 0);
    evidence["results"][0]["body"]["status"] = json!(423.0);
    fs::write(&file, evidence.to_string()).unwrap();
    let (code, report) = run(root, "http-contract", &base, &candidate, &file);
    assert_eq!(code, 1, "{report}");
    assert!(
        report
            .to_string()
            .contains("$.status disagrees with HTTP status")
    );
    evidence["results"][0]["body"]["status"] = json!(422);
    evidence["results"][0]["body"]["detail"] = json!("changed user-visible wording");
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "http-contract", &base, &candidate, &file).0, 0);
    evidence["results"][0]["status"] = json!(200);
    evidence["results"][0]["body"]["type"] = Value::Null;
    evidence["results"][0]["body"]["stack"] = json!("SECRET_STACK_DATA");
    fs::write(&file, evidence.to_string()).unwrap();
    let (code, report) = run(root, "http-contract", &base, &candidate, &file);
    assert_eq!(code, 1, "{report}");
    let text = report.to_string();
    assert!(
        text.contains("status")
            && text.contains("discriminator")
            && text.contains("unexpected property")
    );
    assert!(!text.contains("SECRET_STACK_DATA"));
    evidence["results"][0]["body"] = json!("SECRET_RAW_RESPONSE");
    fs::write(&file, evidence.to_string()).unwrap();
    let (code, report) = run(root, "http-contract", &base, &candidate, &file);
    assert_eq!(code, 1);
    assert!(!report.to_string().contains("SECRET_RAW_RESPONSE"));
    evidence["results"].as_array_mut().unwrap().pop();
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "http-contract", &base, &candidate, &file).0, 2);
}

#[test]
fn shared_adapter_suite_reports_failures_and_incomplete_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let (base, candidate) = setup(root);
    let file = root.join("adapters.json");
    assert_eq!(run(root, "adapter-contract", &base, &candidate, &file).0, 0);
    let original: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let output = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/contracts/produce.py"
        ))
        .env("FIXTURE_OVERWRITE", "true")
        .arg(&candidate)
        .arg(root)
        .output()
        .unwrap();
    assert!(output.status.success());
    let (code, report) = run(root, "adapter-contract", &base, &candidate, &file);
    assert_eq!(code, 1, "{report}");
    assert!(report.to_string().contains("sqlite scenario repeated-save"));
    let mut evidence = original.clone();
    evidence["results"][0]["skipped"] = json!(true);
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "adapter-contract", &base, &candidate, &file).0, 2);
    evidence = original.clone();
    evidence["results"].as_array_mut().unwrap().pop();
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "adapter-contract", &base, &candidate, &file).0, 2);
    evidence = original.clone();
    let duplicate = evidence["results"][0].clone();
    evidence["results"].as_array_mut().unwrap().push(duplicate);
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "adapter-contract", &base, &candidate, &file).0, 2);
    evidence = original;
    evidence["revision"] = json!(base);
    fs::write(&file, evidence.to_string()).unwrap();
    assert_eq!(run(root, "adapter-contract", &base, &candidate, &file).0, 2);

    let updated = json!({"port":"storage", "adapters":["memory","sqlite","disk"],
        "scenarios":{"save-read":"value", "missing":null, "repeated-save":"duplicate"}});
    fs::write(
        root.join(".lint-gate/adapter-contract.json"),
        updated.to_string(),
    )
    .unwrap();
    git(root, &["add", ".lint-gate/adapter-contract.json"]);
    git(root, &["commit", "-qm", "add adapter"]);
    let new_base = git(root, &["rev-parse", "HEAD"]);
    git(root, &["commit", "--allow-empty", "-qm", "new candidate"]);
    let new_candidate = git(root, &["rev-parse", "HEAD"]);
    evidence["revision"] = json!(new_candidate);
    fs::write(&file, evidence.to_string()).unwrap();
    let (code, report) = run(root, "adapter-contract", &new_base, &new_candidate, &file);
    assert_eq!(code, 2, "{report}");
    assert!(report.to_string().contains("missing adapter disk"));
}
