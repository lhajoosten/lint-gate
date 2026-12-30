use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

#[derive(Deserialize)]
struct Report {
    format_version: u32,
    base: String,
    candidate: String,
    status: String,
    plan_sha256: String,
    plan: Option<Plan>,
    source: Option<Source>,
    engines: Vec<Engine>,
    findings: Vec<Finding>,
    diagnostics: Vec<String>,
    tests: Vec<Suite>,
}
mod validation;
type Plan = crate::check::Plan<String>;
#[derive(Deserialize)]
struct Source {
    mode: String,
    files_scanned: usize,
    findings: Vec<Value>,
    diagnostics: Vec<Value>,
    comparison: Option<Value>,
}
#[derive(Deserialize)]
struct Engine {
    id: String,
    engine: String,
    version: String,
    status: String,
    files: usize,
    tsrs_version: Option<String>,
    scope_sha256: String,
    config_sha256: String,
    #[serde(default)]
    issues: Vec<Finding>,
    coverage_gap: Option<Value>,
}
#[derive(Deserialize)]
struct Suite {
    suite: String,
    report: Value,
}
#[derive(Deserialize)]
struct Finding {
    job: String,
    engine: String,
    version: String,
    path: String,
    rule: String,
    message: String,
    severity: String,
    native_severity: String,
    start: Option<Point>,
    end: Option<Point>,
    line: Option<usize>,
    #[serde(default)]
    dependency_path: Vec<String>,
}
#[derive(Deserialize)]
struct Point {
    line: usize,
    column: usize,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Row {
    pub job: String,
    pub level: String,
    pub rule: String,
    pub location: String,
    pub detail: String,
}
pub(super) struct Page {
    pub status: String,
    pub code: u8,
    pub base: String,
    pub candidate: String,
    pub digest: String,
    pub checks: BTreeMap<String, String>,
    pub rows: Vec<Row>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
const LIMIT: u64 = 8 * 1024 * 1024;
pub(super) fn read(path: &Path) -> io::Result<Page> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid("expected a regular check report"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid("report exceeds 8 MiB"));
    }
    let report: Report =
        serde_json::from_slice(&bytes).map_err(|_| invalid("invalid check JSON"))?;
    report.page()
}

impl Report {
    fn validate(&self) -> io::Result<u8> {
        if self.format_version != 1 {
            return Err(invalid("unsupported check format"));
        }
        let mut ids = BTreeSet::new();
        for e in &self.engines {
            if !ids.insert(&e.id) || !e.valid(&self.status) {
                return Err(invalid("inconsistent engine status"));
            }
        }
        self.integrity()?;
        match self.status.as_str() {
            "preview" if self.preview() => Ok(2),
            "incomplete" => Ok(2),
            "passed" | "blocking" => self.completed(),
            _ => Err(invalid("invalid check status")),
        }
    }
    fn preview(&self) -> bool {
        self.plan.is_some()
            && self.source.is_none()
            && self.tests.is_empty()
            && self.findings.is_empty()
            && self.diagnostics.is_empty()
    }
    fn completed(&self) -> io::Result<u8> {
        let source = self
            .source
            .as_ref()
            .ok_or_else(|| invalid("missing source comparison"))?;
        if !self.diagnostics.is_empty() || !source.complete() || self.plan_sha256.len() != 64 {
            return Err(invalid("incomplete evidence in completed report"));
        }
        source.validate(self)?;
        let blocked = self.engines.iter().any(|e| e.status == "blocking")
            || self
                .tests
                .iter()
                .any(|t| matches!(t.report["status"].as_str(), Some("failed" | "blocking")))
            || source.findings.iter().any(|f| f["status"] == "blocking")
            || self.findings.iter().any(|f| f.severity == "error");
        if blocked != (self.status == "blocking") {
            return Err(invalid("contradictory verdict"));
        }
        if self.engines.is_empty() && self.tests.is_empty() {
            return Err(invalid("empty check"));
        }
        Ok(u8::from(blocked))
    }
    fn page(self) -> io::Result<Page> {
        let code = self.validate()?;
        let mut page = Page {
            code,
            status: self.status,
            base: self.base,
            candidate: self.candidate,
            digest: self.plan_sha256,
            checks: BTreeMap::new(),
            rows: Vec::new(),
        };
        page.native(&self.engines, self.findings)?;
        for d in self.diagnostics {
            page.gap("gate", d);
        }
        for t in self.tests {
            page.suite(t)?;
        }
        if let Some(s) = self.source {
            page.source(s);
        }
        if let Some(p) = self.plan {
            page.policy(p)?;
        }
        page.rows.sort();
        Ok(page)
    }
}
impl Source {
    fn complete(&self) -> bool {
        self.diagnostics.is_empty()
            && self.comparison.as_ref().is_some_and(|c| {
                c["status"] == "complete" && c["base_diagnostics"] == serde_json::json!([])
            })
    }
}
impl Engine {
    fn valid(&self, status: &str) -> bool {
        if !self.identity() {
            return false;
        }
        let gaps = !self.issues.is_empty() || self.coverage_gap.is_some();
        match self.status.as_str() {
            "required" => !gaps && status == "preview",
            "passed" => !gaps && status != "preview",
            "blocking" => !gaps && matches!(status, "blocking" | "incomplete"),
            "incomplete" => status == "incomplete",
            _ => false,
        }
    }
}
impl Finding {
    fn validate(&self, e: &Engine, gap: bool) -> io::Result<()> {
        if self.job != e.id
            || self.engine != e.engine
            || self.version != e.version
            || !matches!(self.severity.as_str(), "warn" | "error")
            || !matches!(self.native_severity.as_str(), "warn" | "error")
            || (self.native_severity == "error" && self.severity != "error")
        {
            return Err(invalid("inconsistent finding provenance"));
        }
        if !gap && self.severity == "error" && e.status == "passed" {
            return Err(invalid("error in passing job"));
        }
        Ok(())
    }
    fn row(&self, e: &Engine, gap: bool) -> io::Result<Row> {
        self.validate(e, gap)?;
        let mut location = self.path.clone();
        if let Some(p) = &self.start {
            location.push_str(&format!(":{}:{}", p.line, p.column));
        } else if let Some(line) = self.line {
            location.push_str(&format!(":{line}"));
        }
        let mut detail = format!(
            "{} {} [{}] {}",
            self.engine, self.version, self.native_severity, self.message
        );
        if let Some(end) = &self.end {
            detail.push_str(&format!(" | end {}:{}", end.line, end.column));
        }
        if !self.dependency_path.is_empty() {
            detail.push_str(&format!(" | {}", self.dependency_path.join(" -> ")));
        }
        Ok(Row {
            job: self.job.clone(),
            level: if gap {
                "gap".into()
            } else {
                self.severity.clone()
            },
            rule: self.rule.clone(),
            location,
            detail,
        })
    }
}
impl Page {
    fn native(&mut self, jobs: &[Engine], findings: Vec<Finding>) -> io::Result<()> {
        let engines: BTreeMap<_, _> = jobs.iter().map(|e| (e.id.as_str(), e)).collect();
        for engine in jobs {
            self.engine(engine)?;
        }
        for finding in findings {
            let e = engines
                .get(finding.job.as_str())
                .ok_or_else(|| invalid("unknown job"))?;
            self.rows.push(finding.row(e, false)?);
        }
        Ok(())
    }
    fn gap(&mut self, job: &str, detail: String) {
        self.rows.push(Row {
            job: job.into(),
            level: "gap".into(),
            rule: "incomplete".into(),
            location: String::new(),
            detail,
        });
    }
    fn engine(&mut self, e: &Engine) -> io::Result<()> {
        self.checks.insert(
            format!("engine/{}", e.id),
            format!(
                "{} | {} {} | {} files | config {} | scope {}",
                e.status, e.engine, e.version, e.files, e.config_sha256, e.scope_sha256
            ),
        );
        for f in &e.issues {
            self.rows.push(f.row(e, true)?);
        }
        if let Some(g) = &e.coverage_gap {
            self.gap(&e.id, g.to_string());
        }
        Ok(())
    }
    fn suite(&mut self, t: Suite) -> io::Result<()> {
        let status = t.report["status"]
            .as_str()
            .ok_or_else(|| invalid("missing test status"))?;
        let level = match status {
            "passed" | "not_applicable" => None,
            "incomplete" if self.status == "incomplete" => Some("gap"),
            "failed" | "blocking" if self.code != 0 => Some("error"),
            _ => return Err(invalid("invalid suite status")),
        };
        if let Some(level) = level {
            self.rows.push(Row {
                job: t.suite.clone(),
                level: level.into(),
                rule: "test".into(),
                location: String::new(),
                detail: t.report.to_string(),
            });
        }
        if self
            .checks
            .insert(
                format!("test/{}", t.suite),
                format!("{status} | {}", t.report),
            )
            .is_some()
        {
            return Err(invalid("duplicate suite"));
        }
        Ok(())
    }
    fn source(&mut self, s: Source) {
        self.checks.insert(
            "source".into(),
            format!(
                "{} | {} files | {}",
                s.mode,
                s.files_scanned,
                s.comparison.unwrap_or_default()
            ),
        );
        for d in s.diagnostics {
            self.gap("source", d.to_string());
        }
        for f in s.findings {
            let mut location = f["path"].as_str().unwrap_or_default().to_owned();
            if let Some(p) = f.pointer("/range/start/line") {
                location.push_str(&format!(":{p}"))
            }
            self.rows.push(Row {
                job: "source".into(),
                level: f["severity"].as_str().unwrap_or("gap").into(),
                rule: f["rule"].as_str().unwrap_or("source").into(),
                location,
                detail: f.to_string(),
            });
        }
    }

    fn policy(&mut self, p: Plan) -> io::Result<()> {
        self.checks.insert("policy".into(), p.policy_sha256);
        self.checks.insert(
            "trusted source policy".into(),
            serde_json::to_string(&p.source)?,
        );
        self.checks.insert("runner SHA-256".into(), p.runner_sha256);
        self.checks.insert(
            "changed policies".into(),
            serde_json::to_string(&p.changed_policies)?,
        );
        for j in p.jobs {
            self.checks.insert(
                format!("rules/{}", j.id),
                format!(
                    "root {} | config {} | {}ms | type-aware {} | rules {} | architecture {}",
                    j.root,
                    j.config_path.as_deref().unwrap_or("(generated or inline)"),
                    j.timeout_ms,
                    j.type_aware,
                    serde_json::to_string(&j.rules)?,
                    serde_json::to_string(&j.profile)?
                ),
            );
        }
        for (name, digest) in p.tests {
            self.checks.insert(
                format!(
                    "required test/{}",
                    serde_json::to_value(name)?.as_str().unwrap_or_default()
                ),
                digest,
            );
        }
        Ok(())
    }
}
