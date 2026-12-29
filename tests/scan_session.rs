//! Public-CLI comparisons covering memo misses and deterministic worker ordering.
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

fn config(root: &Path, duplication: bool) {
    let mut policy = json!({"mode":"strict","limits":{"rust":1,"python":1,"tsx":1,"typescript":1},
        "parameter_limits":{"python":2},"exclude":["**/generated/**"]});
    if duplication {
        policy["duplication"] = json!({"minimum_tokens":10})
    }
    fs::write(root.join(".lint-action.json"), policy.to_string()).unwrap();
}

fn write(root: &Path) {
    fs::create_dir_all(root.join("generated")).unwrap();
    fs::write(root.join("generated/bad.py"), "def (((\n").unwrap();
    for index in 0..15 {
        fs::write(
            root.join(format!("module{index:02}.py")),
            format!("def compute_{index}(a, b):\n    if a:\n        return a + b\n    return b\n"),
        )
        .unwrap();
    }
    fs::write(
        root.join("a.ts"),
        "export const yes = (b: boolean) => b && true;",
    )
    .unwrap();
    fs::write(
        root.join("component.tsx"),
        "export const Notice = () => <b>OK</b>;",
    )
    .unwrap();
    fs::write(root.join("lib.rs"), "pub fn run() {}").unwrap();
    config(root, false);
}

fn compare(base: &Path, head: &Path, expected: i32) -> Value {
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_lint-gate"))
            .args(["compare", "--base-root"])
            .arg(base)
            .arg("--root")
            .arg(head)
            .arg("--explain")
            .output()
            .unwrap()
    };
    let result = run();
    assert_eq!(
        result.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert!(result.stderr.is_empty());
    assert_eq!(result.stdout, run().stdout);
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn selection_and_exact_source_bytes_are_independent_on_every_side() {
    let base = tempfile::tempdir().unwrap();
    let head = tempfile::tempdir().unwrap();
    let (a, b) = (base.path(), head.path());
    write(a);
    write(b);
    let unchanged = compare(a, b, 1);
    assert_eq!(unchanged["files_scanned"], 18);
    assert_eq!(unchanged["comparison"]["status"], "complete");
    // Same-size source change and unrelated candidate policy cannot inherit a base result.
    let size = fs::read(b.join("module00.py")).unwrap().len();
    let changed = "def compute_0(a,b,c):\n    return a + b + c\n";
    fs::write(b.join("module00.py"), format!("{changed:<size$}")).unwrap();
    fs::write(b.join(".lint-action.json"), r#"{"mode":"report-only"}"#).unwrap();
    fs::rename(b.join("module02.py"), b.join("renamed.py")).unwrap();
    fs::remove_file(b.join("module03.py")).unwrap();
    let changed = compare(a, b, 1);
    assert_eq!(changed["files_scanned"], 17);
    assert_eq!(changed["comparison"]["status"], "complete");
    assert!(
        changed["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "parameter-count" && f["path"] == "module00.py")
    );
    let paths = changed["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(paths.contains(&"renamed.py"));
    assert!(!paths.contains(&"module03.py"));
    fs::write(a.join("module11.py"), "def invalid(:\n").unwrap();
    let invalid = compare(a, b, 1);
    assert_eq!(invalid["comparison"]["status"], "unavailable");
    assert!(
        !invalid["comparison"]["base_diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    fs::write(b.join("module12.py"), [0xff, 0xff]).unwrap();
    let invalid = compare(a, b, 2);
    assert!(!invalid["diagnostics"].as_array().unwrap().is_empty());
}

#[test]
fn token_budget_and_cross_file_matching_stay_repository_wide() {
    let base = tempfile::tempdir().unwrap();
    let head = tempfile::tempdir().unwrap();
    write(base.path());
    write(head.path());
    config(base.path(), true);
    let snippet = "export function example(n:number){ const x=n*3; const y=x-2; return x+y+5; }";
    for root in [base.path(), head.path()] {
        fs::write(root.join("original.ts"), snippet).unwrap();
    }
    fs::write(head.path().join("copy.ts"), snippet).unwrap();
    let report = compare(base.path(), head.path(), 1);
    assert_eq!(report["comparison"]["status"], "complete");
    let duplicates = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["rule"] == "source-duplication")
        .collect::<Vec<_>>();
    assert!(!duplicates.is_empty());
    fs::remove_file(head.path().join("copy.ts")).unwrap();
    let report = compare(base.path(), head.path(), 1);
    assert!(
        !report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "source-duplication")
    );
}

fn scan(root: &Path, selection: &[&str], expected: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_lint-gate"))
        .args(["scan", "--root"])
        .arg(root)
        .args(selection)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn explicit_scope_is_deterministic_and_never_grants_an_empty_selection() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    fs::write(
        root.join(".lint-action.json"),
        r#"{"mode":"strict","limits":{"python":1},"allow_empty":true}"#,
    )
    .unwrap();
    fs::write(root.join("note.txt"), "literal\n").unwrap();
    scan(root, &[], 0);
    scan(root, &["."], 2);
    scan(root, &["note.txt"], 2);
    fs::write(root.join("app.py"), "amount = 42\n").unwrap();
    let full = scan(root, &[], 0);
    assert_eq!(full, scan(root, &["."], 0));
    let bad = scan(
        root,
        &[".git/config", "../app.py", "app.py", "missing.py"],
        2,
    );
    assert_eq!(bad["files_scanned"], 1);
    assert_eq!(bad["diagnostics"].as_array().unwrap().len(), 3);
    assert_eq!(
        bad,
        scan(
            root,
            &["app.py", "missing.py", "../app.py", ".git/config"],
            2
        )
    );
}

#[cfg(unix)]
#[test]
fn unreadable_or_non_utf8_tree_entries_never_disappear_from_strict_reports() {
    use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    config(root, false);
    fs::write(root.join("ok.py"), "x=1\n").unwrap();
    let bad = root.join(std::ffi::OsStr::from_bytes(b"bad-\xff.py"));
    fs::write(&bad, "x=1\n").unwrap();
    let report = scan(root, &[], 2);
    assert_eq!(report["files_scanned"], 1);
    assert!(report["diagnostics"].to_string().contains("not UTF-8"));
    fs::remove_file(bad).unwrap();
    let directory = root.join("blocked");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("omitted.py"), "x=1\n").unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&directory).is_err() {
        let failure = scan(root, &[], 2);
        assert!(failure["diagnostics"].to_string().contains("blocked"));
    }
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(scan(root, &[], 0)["files_scanned"], 2);
}
