use crate::model::{Diagnostic, ErrorKind};
use crate::policy::{Mode, Policy, Severity, normal_relative_path};
use crate::{Detail, Finding as ReportFinding, Report, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod frozen;
mod oxc;

const VERSION: &str = "17.3.8";
const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub roots: Vec<String>,
    pub rules: Value,
    #[serde(default)]
    pub options: serde_json::Map<String, Value>,
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.roots.is_empty()
            || self.roots.len() > 32
            || self.roots.iter().any(|root| {
                !normal_relative_path(Path::new(root)) || root.starts_with('-') || root.len() > 1024
            })
        {
            return Err("architecture roots must be bounded repository-relative paths".into());
        }
        self.validate_rules()?;
        self.validate_options()
    }

    fn validate_rules(&self) -> Result<(), String> {
        let Some(rules) = self.rules.as_object() else {
            return Err("architecture rules must be a declarative object".into());
        };
        if rules.is_empty()
            || rules
                .keys()
                .any(|key| !["forbidden", "allowed", "required"].contains(&key.as_str()))
        {
            return Err(
                "architecture rules only support native forbidden, allowed and required arrays"
                    .into(),
            );
        }
        if rules.values().any(|value| !value.is_array()) {
            return Err("architecture rule groups must be arrays".into());
        }
        Ok(())
    }

    fn validate_options(&self) -> Result<(), String> {
        if self.options.keys().any(|key| {
            ![
                "exclude",
                "doNotFollow",
                "tsPreCompilationDeps",
                "moduleSystems",
                "tsConfig",
                "enhancedResolveOptions",
            ]
            .contains(&key.as_str())
        }) {
            return Err("unsupported architecture resolution option".into());
        }
        if let Some(tsconfig) = self.options.get("tsConfig") {
            let Some(name) = tsconfig.get("fileName").and_then(Value::as_str) else {
                return Err("tsConfig requires a repository-relative fileName".into());
            };
            if tsconfig.as_object().is_none_or(|value| value.len() != 1)
                || !normal_relative_path(Path::new(name))
            {
                return Err("tsConfig requires a repository-relative fileName".into());
            }
        }
        if let Some(options) = self.options.get("enhancedResolveOptions") {
            validate_resolver_options(options)?;
        }
        Ok(())
    }
}

fn validate_resolver_options(options: &Value) -> Result<(), String> {
    let Some(options) = options.as_object() else {
        return Err("enhancedResolveOptions must be a declarative object".into());
    };
    if options.iter().any(|(key, value)| {
        !matches!(key.as_str(), "exportsFields" | "conditionNames")
            || !value.as_array().is_some_and(|items| {
                items.len() <= 32
                    && items.iter().all(|item| {
                        item.as_str()
                            .is_some_and(|name| !name.is_empty() && name.len() <= 128)
                    })
            })
    }) {
        return Err("enhancedResolveOptions only supports bounded exportsFields and conditionNames string arrays".into());
    }
    Ok(())
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Finding {
    pub rule: String,
    pub path: String,
    pub target: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cycle: Vec<String>,
}

#[derive(Default, Serialize)]
pub(crate) struct Delta {
    added: Vec<Violation>,
    removed: Vec<Violation>,
    unchanged: usize,
}

#[derive(Clone, Serialize)]
struct Violation {
    #[serde(flatten)]
    detail: Finding,
    severity: Severity,
}

fn violations(report: &Report) -> impl Iterator<Item = Violation> + '_ {
    report
        .findings
        .iter()
        .filter_map(|item| match &item.detail {
            Detail::Architecture(detail) => Some(Violation {
                detail: detail.clone(),
                severity: item.severity,
            }),
            _ => None,
        })
}

// Compare multisets. A changed edge, cycle or severity is a removal and an addition.
fn delta(base: &Report, candidate: &Report) -> Delta {
    let mut counts = std::collections::BTreeMap::new();
    for (side, report) in [base, candidate].into_iter().enumerate() {
        for item in violations(report) {
            let key = (item.detail.clone(), item.severity == Severity::Error);
            counts.entry(key).or_insert((item, [0usize; 2])).1[side] += 1;
        }
    }
    let mut result = Delta::default();
    for (item, [before, after]) in counts.into_values() {
        result.unchanged += before.min(after);
        result.added.extend(std::iter::repeat_n(
            item.clone(),
            after.saturating_sub(before),
        ));
        result
            .removed
            .extend(std::iter::repeat_n(item, before.saturating_sub(after)));
    }
    result
}

pub(crate) fn compare(
    input: crate::ArchitectureInput<'_>,
    base: Option<&Path>,
    candidate: &Path,
    policy: &Policy,
    comparison: &mut crate::comparison::Comparison,
    report: &mut Report,
) {
    match input {
        crate::ArchitectureInput::Candidate(root) => {
            append(root.unwrap_or(candidate), policy, report)
        }
        crate::ArchitectureInput::SourceTrees { protected } => {
            analyze(candidate, policy, report, protected);
            if let Some(root) = base {
                let mut previous = Report::new();
                analyze(root, policy, &mut previous, protected);
                if comparison.status == "complete"
                    && report.diagnostics.is_empty()
                    && previous.diagnostics.is_empty()
                {
                    comparison.set_architecture(delta(&previous, report));
                    return;
                }
                comparison.base_diagnostics.extend(previous.diagnostics);
            }
        }
    }
    comparison.status = "unavailable";
    comparison.unchanged = None;
    comparison.changes.clear();
    if comparison.reason.is_none() {
        comparison.unavailable("architecture_comparison_unavailable");
    }
}

fn failure(kind: ErrorKind, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(kind, None, message)
}

fn engine() -> PathBuf {
    std::env::var_os("LINT_GATE_DEPCRUISE")
        .filter(|value| !value.is_empty())
        .map_or_else(|| PathBuf::from("depcruise"), PathBuf::from)
}

fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    command
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn run_bounded(mut command: Command) -> Result<(std::process::ExitStatus, Vec<u8>), Diagnostic> {
    let mut child = command.stdout(Stdio::piped()).spawn().map_err(|error| {
        failure(
            ErrorKind::ArchitectureTool,
            format!("cannot start dependency-cruiser: {error}"),
        )
    })?;
    let stdout = child.stdout.take().expect("piped output");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = sender.send(result);
    });
    let start = Instant::now();
    loop {
        if let Ok(result) = receiver.try_recv() {
            let bytes = match result {
                Ok(bytes) => bytes,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failure(ErrorKind::ArchitectureTool, error.to_string()));
                }
            };
            if bytes.len() as u64 > OUTPUT_LIMIT {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failure(
                    ErrorKind::ArchitectureOutput,
                    "dependency-cruiser output exceeded 8 MiB",
                ));
            }
            loop {
                if let Some(status) = child
                    .try_wait()
                    .map_err(|error| failure(ErrorKind::ArchitectureTool, error.to_string()))?
                {
                    return Ok((status, bytes));
                }
                if start.elapsed() >= TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failure(
                        ErrorKind::ArchitectureTool,
                        "dependency-cruiser timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if start.elapsed() >= TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failure(
                ErrorKind::ArchitectureTool,
                "dependency-cruiser timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn verify_version(program: &Path) -> Result<(), Diagnostic> {
    let mut version = command(program);
    version.arg("--version");
    let (status, bytes) = run_bounded(version)?;
    if !status.success() || std::str::from_utf8(&bytes).ok().map(str::trim) != Some(VERSION) {
        return Err(failure(
            ErrorKind::ArchitectureTool,
            format!("dependency-cruiser {VERSION} is required"),
        ));
    }
    Ok(())
}

fn check_paths(root: &Path, config: &Config) -> Result<(), Diagnostic> {
    let root = root
        .canonicalize()
        .map_err(|error| failure(ErrorKind::ArchitectureTool, error.to_string()))?;
    let paths = config.roots.iter().map(String::as_str).chain(
        config
            .options
            .get("tsConfig")
            .and_then(|value| value.get("fileName"))
            .and_then(Value::as_str),
    );
    for path in paths {
        let resolved = root.join(path).canonicalize().map_err(|error| {
            failure(
                ErrorKind::ArchitectureTool,
                format!("architecture path {path}: {error}"),
            )
        })?;
        if !resolved.starts_with(&root) {
            return Err(failure(
                ErrorKind::ArchitectureTool,
                format!("architecture path {path} leaves the repository"),
            ));
        }
    }
    Ok(())
}

fn validate_module(module: &Value, root: &Path) -> Result<(u64, bool), Diagnostic> {
    let source = module
        .get("source")
        .and_then(Value::as_str)
        .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "missing module source"))?;
    let deps = module
        .get("dependencies")
        .and_then(Value::as_array)
        .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "missing module dependencies"))?;
    if module.get("coreModule") == Some(&Value::Bool(true)) {
        validate_core_module(module, source, deps)?;
        return Ok((0, false));
    }
    if module.get("couldNotResolve") == Some(&Value::Bool(true)) {
        if !is_unfollowed_leaf(module, deps) {
            return Err(failure(
                ErrorKind::ArchitectureOutput,
                "invalid unresolved module entry",
            ));
        }
        return Ok((0, true));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|error| failure(ErrorKind::ArchitectureTool, error.to_string()))?;
    if !normal_relative_path(Path::new(source))
        || !root
            .join(source)
            .canonicalize()
            .is_ok_and(|path| path.starts_with(&canonical_root))
    {
        return Err(failure(
            ErrorKind::ArchitectureOutput,
            "dependency-cruiser module leaves the repository",
        ));
    }
    let mut unresolved = false;
    for dependency in deps {
        let missing = dependency
            .get("couldNotResolve")
            .and_then(Value::as_bool)
            .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "missing resolution status"))?;
        unresolved |= missing;
    }
    Ok((deps.len() as u64, unresolved))
}

fn is_unfollowed_leaf(module: &Value, deps: &[Value]) -> bool {
    module.get("followable") == Some(&Value::Bool(false)) && deps.is_empty()
}

fn validate_core_module(module: &Value, source: &str, deps: &[Value]) -> Result<(), Diagnostic> {
    if !normal_relative_path(Path::new(source.strip_prefix("node:").unwrap_or(source)))
        || !is_unfollowed_leaf(module, deps)
        || module.get("couldNotResolve") != Some(&Value::Bool(false))
    {
        return Err(failure(
            ErrorKind::ArchitectureOutput,
            "invalid core module entry",
        ));
    }
    Ok(())
}

fn validate_graph(
    report: &Value,
    summary: &serde_json::Map<String, Value>,
    root: &Path,
) -> Result<bool, Diagnostic> {
    let modules = report
        .get("modules")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            failure(
                ErrorKind::ArchitectureOutput,
                "missing dependency-cruiser modules",
            )
        })?;
    let total = summary
        .get("totalCruised")
        .and_then(Value::as_u64)
        .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "missing module count"))?;
    if total == 0 || total != modules.len() as u64 {
        return Err(failure(
            ErrorKind::ArchitectureOutput,
            "incomplete dependency-cruiser module graph",
        ));
    }
    let mut unresolved = false;
    let mut dependency_count = 0u64;
    for module in modules {
        let (count, missing) = validate_module(module, root)?;
        dependency_count += count;
        unresolved |= missing;
    }
    if summary
        .get("totalDependenciesCruised")
        .and_then(Value::as_u64)
        != Some(dependency_count)
        || ["error", "warn", "info", "ignore"]
            .iter()
            .any(|key| summary.get(*key).and_then(Value::as_u64).is_none())
    {
        return Err(failure(
            ErrorKind::ArchitectureOutput,
            "incomplete dependency-cruiser summary",
        ));
    }
    Ok(unresolved)
}

fn parse_cycle(violation: &Value) -> Result<Vec<String>, Diagnostic> {
    match violation.get("cycle") {
        None => Ok(Vec::new()),
        Some(value) => Ok(value
            .as_array()
            .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "invalid cycle"))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .or_else(|| value.get("name").and_then(Value::as_str))
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "invalid cycle item"))
            })
            .collect::<Result<Vec<_>, _>>()?),
    }
}

fn violation_severity(
    rule: &serde_json::Map<String, Value>,
) -> Result<Option<Severity>, Diagnostic> {
    match rule.get("severity").and_then(Value::as_str) {
        Some("ignore") => Ok(None),
        Some("info" | "warn") => Ok(Some(Severity::Warn)),
        Some("error") => Ok(Some(Severity::Error)),
        _ => Err(failure(
            ErrorKind::ArchitectureOutput,
            "invalid violation severity",
        )),
    }
}

fn parse_violation(violation: &Value, mode: Mode) -> Result<Option<ReportFinding>, Diagnostic> {
    let text = |key| {
        violation
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                failure(
                    ErrorKind::ArchitectureOutput,
                    format!("invalid violation {key}"),
                )
            })
    };
    let rule = violation
        .get("rule")
        .and_then(Value::as_object)
        .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "invalid violation rule"))?;
    let name = rule
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| failure(ErrorKind::ArchitectureOutput, "missing violation rule name"))?;
    let Some(severity) = violation_severity(rule)? else {
        return Ok(None);
    };
    let cycle = parse_cycle(violation)?;
    let path = text("from")?.to_owned();
    if !normal_relative_path(Path::new(&path)) {
        return Err(failure(
            ErrorKind::ArchitectureOutput,
            "invalid importer path",
        ));
    }
    Ok(Some(ReportFinding {
        detail: Detail::Architecture(Finding {
            rule: format!("dependency-cruiser/{name}"),
            path,
            target: text("to")?.to_owned(),
            cycle,
        }),
        limit: None,
        severity,
        status: if severity == Severity::Error && mode != Mode::ReportOnly {
            Status::Blocking
        } else {
            Status::Reported
        },
    }))
}

fn alternatives(bytes: &[u8], root: &Path) -> bool {
    serde_json::from_slice(bytes)
        .ok()
        .and_then(|report| oxc::verified(root, &report))
        .is_some()
}

fn parse(raw: &[u8], mode: Mode, root: &Path) -> Result<(Vec<ReportFinding>, bool), Diagnostic> {
    let report: Value = serde_json::from_slice(raw).map_err(|error| {
        failure(
            ErrorKind::ArchitectureOutput,
            format!("invalid dependency-cruiser JSON: {error}"),
        )
    })?;
    parse_value(&report, mode, root)
}

pub(crate) fn parse_value(
    report: &Value,
    mode: Mode,
    root: &Path,
) -> Result<(Vec<ReportFinding>, bool), Diagnostic> {
    let summary = report
        .get("summary")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            failure(
                ErrorKind::ArchitectureOutput,
                "missing dependency-cruiser summary",
            )
        })?;
    let violations = summary
        .get("violations")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            failure(
                ErrorKind::ArchitectureOutput,
                "missing dependency-cruiser violations",
            )
        })?;
    let unresolved = validate_graph(report, summary, root)?;
    let mut findings = Vec::new();
    for violation in violations {
        if let Some(finding) = parse_violation(violation, mode)? {
            findings.push(finding);
        }
    }
    findings.sort_by(|left, right| {
        let (Detail::Architecture(left), Detail::Architecture(right)) =
            (&left.detail, &right.detail)
        else {
            unreachable!()
        };
        (&left.path, &left.target, &left.rule, &left.cycle).cmp(&(
            &right.path,
            &right.target,
            &right.rule,
            &right.cycle,
        ))
    });
    Ok((findings, unresolved))
}

pub fn append(root: &Path, policy: &Policy, report: &mut Report) {
    analyze(root, policy, report, false)
}
fn analyze(root: &Path, policy: &Policy, report: &mut Report, protected: bool) {
    let Some(config) = &policy.architecture else {
        return;
    };
    if let Err(diagnostic) = run(root, config, policy.mode, report, protected) {
        report.diagnostics.push(diagnostic);
    }
}

fn native_config(config: &Config, sealed: bool) -> Result<tempfile::NamedTempFile, Diagnostic> {
    let mut native = config.rules.as_object().expect("validated rules").clone();
    let mut options = config.options.clone();
    if sealed {
        options.entry("enhancedResolveOptions").or_insert(
            json!({"exportsFields":["exports"],"conditionNames":["import","node","default"]}),
        );
    }
    options.entry("tsPreCompilationDeps").or_insert(json!(true));
    native.insert("options".into(), json!(options));
    let mut file = tempfile::Builder::new()
        .suffix(".json")
        .tempfile()
        .map_err(|error| failure(ErrorKind::ArchitectureTool, error.to_string()))?;
    serde_json::to_writer(&mut file, &native)
        .map_err(|error| failure(ErrorKind::ArchitectureTool, error.to_string()))?;
    file.flush()
        .map_err(|error| failure(ErrorKind::ArchitectureTool, error.to_string()))?;
    Ok(file)
}

fn run(
    root: &Path,
    config: &Config,
    mode: Mode,
    report: &mut Report,
    protected: bool,
) -> Result<(), Diagnostic> {
    check_paths(root, config)?;
    let program = engine();
    verify_version(&program)?;
    let sealed = protected
        && frozen::attach(root).map_err(|e| {
            failure(
                ErrorKind::ArchitectureTool,
                format!("frozen dependencies: {e}"),
            )
        })?;
    let file = native_config(config, sealed)?;
    let mut process = command(&program);
    process
        .current_dir(root)
        .arg("--config")
        .arg(file.path())
        .args(["--output-type", "json"])
        .args(&config.roots);
    let (status, bytes) = run_bounded(process)?;
    let (findings, unresolved) = parse(&bytes, mode, root)?;
    validate_exit(status, &findings)?;
    report.findings.extend(findings);
    if unresolved && !(sealed && alternatives(&bytes, root)) {
        return Err(failure(
            ErrorKind::ArchitectureOutput,
            "dependency-cruiser reported unresolved dependencies; check candidate dependency installation and resolver options",
        ));
    }
    Ok(())
}

fn validate_exit(
    status: std::process::ExitStatus,
    findings: &[ReportFinding],
) -> Result<(), Diagnostic> {
    if !matches!(status.code(), Some(0 | 1)) {
        return Err(failure(
            ErrorKind::ArchitectureTool,
            "dependency-cruiser failed to complete",
        ));
    }
    if !status.success()
        && !findings
            .iter()
            .any(|finding| finding.severity == Severity::Error)
    {
        return Err(failure(
            ErrorKind::ArchitectureTool,
            "dependency-cruiser exited unsuccessfully without an error violation",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn report(severity: &str, unresolved: bool) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "modules": [{"source":"src/a.ts", "dependencies":[{"couldNotResolve":unresolved}]}],
            "summary": {
                "totalCruised":1, "totalDependenciesCruised":1,
                "error":1, "warn":0, "info":0, "ignore":0,
                "violations":[{"from":"src/a.ts", "to":"src/b.ts", "rule":{"name":"provider-boundary", "severity":severity}}]
            }
        })).unwrap()
    }

    #[test]
    fn native_severity_and_mode_control_the_gate() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("src/a.ts"), "").unwrap();
        let (strict, unresolved) =
            parse(&report("error", false), Mode::Strict, root.path()).unwrap();
        assert!(!unresolved);
        assert_eq!(strict.len(), 1);
        assert!(strict[0].status == Status::Blocking);
        let (baseline, _) = parse(&report("error", false), Mode::Baseline, root.path()).unwrap();
        assert!(baseline[0].status == Status::Blocking);
        let (advisory, _) = parse(&report("error", false), Mode::ReportOnly, root.path()).unwrap();
        assert!(advisory[0].status == Status::Reported);
        let (warnings, _) = parse(&report("warn", false), Mode::Strict, root.path()).unwrap();
        assert!(warnings[0].status == Status::Reported);
        let (ignored, _) = parse(&report("ignore", false), Mode::Strict, root.path()).unwrap();
        assert!(ignored.is_empty());
    }

    #[test]
    fn resolver_options_accept_only_declarative_package_export_settings() {
        assert!(
            validate_resolver_options(
                &json!({"exportsFields":["exports"], "conditionNames":["import", "types"]})
            )
            .is_ok()
        );
        assert!(validate_resolver_options(&json!({"plugins":["./candidate.js"]})).is_err());
        assert!(validate_resolver_options(&json!({"conditionNames":[true]})).is_err());
    }

    #[test]
    fn incomplete_or_unsafe_engine_output_is_not_clean() {
        let root = tempfile::tempdir().unwrap();
        assert!(parse(br#"{"summary":{},"modules":[]}"#, Mode::Strict, root.path()).is_err());
        assert!(parse(&report("error", false), Mode::Strict, root.path()).is_err());
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("src/a.ts"), "").unwrap();
        let (_, unresolved) = parse(&report("error", true), Mode::Strict, root.path()).unwrap();
        assert!(unresolved);
    }
}
