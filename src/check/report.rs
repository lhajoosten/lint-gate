use super::evidence::{Inputs, Run, Suite};
use super::plan::{Job, Plan, Severity, Test};
use super::{Engine, Input, Result, cargo, graph, import_linter, native};
use serde::Serialize;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Finding {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Position>,
    pub job: String,
    pub engine: Engine,
    pub version: &'static str,
    pub rule: String,
    pub severity: Severity,
    pub native_severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dependency_path: Vec<String>,
}

impl Finding {
    pub fn new(
        job: &Job,
        path: String,
        rule: String,
        native: Severity,
        message: String,
    ) -> Result<Self> {
        if message.trim().is_empty() || message.len() > 8192 {
            return Err("invalid diagnostic message".into());
        }
        let severity = if job.profile.is_some() || native::incomplete(job.engine, &rule) {
            Severity::Error
        } else {
            let mapped = job
                .rules
                .get(&rule)
                .ok_or_else(|| format!("unmapped rule {rule:?}"))?;
            native.max(*mapped)
        };
        Ok(Self {
            path,
            start: None,
            end: None,
            line: None,
            job: job.id.clone(),
            engine: job.engine,
            version: job.version,
            rule,
            severity,
            native_severity: native,
            message,
            dependency_path: Vec::new(),
        })
    }

    pub fn located(mut self, start: Position, end: Option<Position>) -> Result<Self> {
        if start.line == 0 || start.column == 0 || end.is_some_and(|p| p.column == 0 || p < start) {
            return Err("invalid native source range".into());
        }
        self.start = Some(start);
        self.end = end;
        Ok(self)
    }
}

/// A diagnostic can be valid even when another required target was skipped.
pub struct Outcome {
    pub findings: Vec<Finding>,
    pub incomplete: Option<String>,
}

#[derive(Serialize)]
struct JobStatus {
    id: String,
    engine: Engine,
    version: &'static str,
    files: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    tsrs_version: Option<&'static str>,
    status: &'static str,
    config_sha256: String,
    scope_sha256: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    issues: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    coverage_gap: Option<super::type_coverage::Gap>,
}

#[derive(Serialize)]
pub struct Report {
    format_version: u32,
    base: String,
    candidate: String,
    pub status: &'static str,
    #[serde(skip)]
    pub code: u8,
    pub plan_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<crate::Report>,
    engines: Vec<JobStatus>,
    findings: Vec<Finding>,
    diagnostics: Vec<String>,
    tests: Vec<serde_json::Value>,
}

impl Report {
    pub fn new(input: &Input) -> Self {
        Self {
            format_version: 1,
            base: input.base.clone(),
            candidate: input.candidate.clone(),
            status: "passed",
            code: 0,
            plan_sha256: String::new(),
            plan: None,
            source: None,
            engines: Vec::new(),
            findings: Vec::new(),
            diagnostics: Vec::new(),
            tests: Vec::new(),
        }
    }

    pub fn requirements(&mut self, plan: &Plan, preview: bool) {
        let status = if preview { "required" } else { "incomplete" };
        self.engines = plan
            .jobs
            .iter()
            .map(|job| JobStatus {
                id: job.id.clone(),
                engine: job.engine,
                version: job.version,
                files: job.files.len(),
                tsrs_version: job.tsrs_version,
                status,
                config_sha256: job.config_sha256.clone(),
                scope_sha256: job.scope_sha256.clone(),
                issues: Vec::new(),
                coverage_gap: None,
            })
            .collect();
    }
    pub fn fail(&mut self, reason: String) {
        self.diagnostics.push(reason);
        self.raise(2);
    }

    fn raise(&mut self, code: u8) {
        self.code = self.code.max(code);
        self.status = label(self.code);
    }

    pub fn source(&mut self, source: crate::Report) {
        if !source
            .comparison
            .as_ref()
            .is_some_and(|c| c.status == "complete" && c.base_diagnostics.is_empty())
        {
            self.fail("source comparison incomplete".into());
        }
        self.raise(source.status());
        self.source = Some(source);
    }

    pub fn verify(
        &mut self,
        input: &Input,
        tree: &Path,
        plan: &Plan,
        inputs: Inputs,
    ) -> Result<()> {
        for (index, job) in plan.jobs.iter().enumerate() {
            let run = inputs.runs.get(&job.id).ok_or("missing required job")?;
            self.engine(index, job, analyze(job, run, tree), tree);
        }
        for suite in inputs.tests.into_values() {
            let (body, code) = evaluate(input, suite)?;
            self.tests.push(body);
            self.raise(code);
        }
        self.findings.sort();
        Ok(())
    }

    fn type_gap(&mut self, index: usize, job: &Job, tree: &Path) -> Option<String> {
        match super::type_coverage::first(job, tree) {
            Ok(Some(gap)) => {
                let message = gap.describe();
                self.engines[index].coverage_gap = Some(gap);
                Some(message)
            }
            Ok(None) => None,
            Err(error) => Some(error),
        }
    }

    fn engine(&mut self, index: usize, job: &Job, parsed: Result<Outcome>, tree: &Path) {
        let code = match parsed {
            Err(message) => {
                self.fail(format!("{}: {message}", job.id));
                2
            }
            Ok(Outcome {
                mut findings,
                incomplete,
            }) => {
                findings.sort();
                findings.dedup();
                let (issues, defects): (Vec<_>, Vec<_>) = findings
                    .into_iter()
                    .partition(|f| native::incomplete(f.engine, &f.rule));
                let blocking = defects.iter().any(|f| f.severity == Severity::Error);
                self.findings.extend(defects);
                let incomplete = incomplete.or_else(|| {
                    issues.first().map(|first| {
                        format!(
                            "incomplete analysis at {} ({}), see engine issues",
                            first.path, first.rule
                        )
                    })
                });
                let incomplete = incomplete.or_else(|| self.type_gap(index, job, tree));
                self.engines[index].issues = issues;
                if let Some(message) = incomplete {
                    self.fail(format!("{}: {message}", job.id));
                    2
                } else {
                    u8::from(blocking)
                }
            }
        };
        self.raise(code);
        self.engines[index].status = label(code);
    }
}

fn label(code: u8) -> &'static str {
    match code {
        0 => "passed",
        1 => "blocking",
        _ => "incomplete",
    }
}

fn analyze(job: &Job, run: &Run, tree: &Path) -> Result<Outcome> {
    run.validate(job)?;
    let findings = match job.engine {
        Engine::Clippy => return cargo::clippy(job, run, tree),
        Engine::CargoMetadata => cargo::metadata(job, run, tree),
        Engine::ImportLinter => import_linter::parse(job, run, tree),
        Engine::DependencyCruiser => graph::parse(job, run, tree),
        _ => native::parse(job, run, tree),
    }?;
    Ok(Outcome {
        findings,
        incomplete: None,
    })
}

fn evaluate(input: &Input, suite: Suite) -> Result<(serde_json::Value, u8)> {
    let mut file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    file.write_all(suite.evidence.as_bytes())
        .map_err(|e| e.to_string())?;
    let (result, code) = if suite.suite == Test::Coverage {
        let (report, code) = crate::coverage::calculate(
            &input.root,
            &input.base,
            &input.candidate,
            &input.candidate,
            file.path(),
            "",
        );
        (serde_json::to_value(report), code)
    } else {
        let (report, code) = crate::contracts::calculate(
            &input.root,
            &input.base,
            &input.candidate,
            file.path(),
            suite.suite == Test::Http,
        );
        (serde_json::to_value(report), code)
    };
    let report = result.map_err(|e| e.to_string())?;
    Ok((
        serde_json::json!({"suite":suite.suite,"report":report}),
        code,
    ))
}
