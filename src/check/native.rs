//! Pinned tool wire formats. All report columns are one-based UTF-8 bytes.
use super::evidence::Run;
use super::plan::{Job, Severity};
use super::report::{Finding, Position};
use super::{Engine, Result};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

pub fn parse(job: &Job, run: &Run, tree: &Path) -> Result<Vec<Finding>> {
    let cx = Context { job, run, tree };
    let findings = match job.engine {
        Engine::Ruff => cx.ruff()?,
        Engine::Ty => cx.ty()?,
        Engine::Oxlint => cx.oxlint()?,
        Engine::Eslint => cx.eslint()?,
        _ => return Err("invalid lint engine".into()),
    };
    if run.exit_code != i32::from(failed(job.engine, &findings)) {
        return Err("lint exit status contradicts diagnostics".into());
    }
    Ok(findings)
}

struct Context<'a> {
    job: &'a Job,
    run: &'a Run,
    tree: &'a Path,
}

pub fn decode<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|e| format!("invalid native JSON: {e}"))
}

fn severity(value: &str) -> Result<Severity> {
    match value {
        "warning" => Ok(Severity::Warn),
        "error" => Ok(Severity::Error),
        _ => Err("invalid severity".into()),
    }
}

fn character_position(text: &str, line: usize, column: usize, utf16: bool) -> Result<Position> {
    let row = text
        .split('\n')
        .nth(line.checked_sub(1).ok_or("invalid line")?)
        .ok_or("line exceeds source")?;
    let mut units = 1;
    for (offset, c) in row.char_indices() {
        if column == units {
            return Ok(Position {
                line,
                column: offset + 1,
            });
        }
        units += if utf16 { c.len_utf16() } else { 1 };
    }
    if column != units {
        return Err("column exceeds source or splits a character".into());
    }
    Ok(Position {
        line,
        column: row.len() + 1,
    })
}

pub fn byte_position(text: &str, offset: usize) -> Result<Position> {
    let prefix = text.get(..offset).ok_or("byte offset outside source")?;
    let line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().unwrap_or_default().len() + 1;
    Ok(Position { line, column })
}

pub fn source(tree: &Path, path: &str) -> Result<String> {
    let raw = crate::policy::bounded_read(&tree.join(path), crate::policy::MAX_FILE_BYTES)
        .map_err(|e| e.to_string())?
        .ok_or("source exceeds input limit")?;
    String::from_utf8(raw).map_err(|_| "source is not UTF-8".into())
}

#[derive(Deserialize)]
struct Point {
    row: usize,
    column: usize,
}

#[derive(Deserialize)]
struct Ruff {
    filename: String,
    code: String,
    severity: String,
    message: String,
    location: Point,
    end_location: Point,
}

impl Context<'_> {
    fn ruff(&self) -> Result<Vec<Finding>> {
        let data: Vec<Ruff> = decode(&self.run.stdout)?;
        data.into_iter()
            .map(|item| {
                let path = self.run.file(self.job, &item.filename)?;
                let text = source(self.tree, &path)?;
                let point = |p: Point| character_position(&text, p.row, p.column, false);
                Finding::new(
                    self.job,
                    path,
                    item.code,
                    severity(&item.severity)?,
                    item.message,
                )?
                .located(point(item.location)?, Some(point(item.end_location)?))
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct Sarif {
    version: String,
    runs: Vec<SarifRun>,
}
#[derive(Deserialize)]
struct SarifRun {
    tool: Tool,
    results: Vec<Ty>,
}
#[derive(Deserialize)]
struct Tool {
    driver: Driver,
}
#[derive(Deserialize)]
struct Driver {
    name: String,
    version: String,
    rules: Vec<Rule>,
}
#[derive(Deserialize)]
struct Rule {
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ty {
    rule_id: String,
    level: String,
    message: Message,
    locations: Vec<Location>,
}
#[derive(Deserialize)]
struct Message {
    text: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    physical_location: Physical,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Physical {
    artifact_location: Artifact,
    region: Region,
}
#[derive(Deserialize)]
struct Artifact {
    uri: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Region {
    start_line: usize,
    start_column: usize,
    end_line: usize,
    end_column: usize,
}

fn file_uri(value: &str) -> Result<String> {
    let mut bytes = value
        .strip_prefix("file://")
        .filter(|s| s.starts_with('/'))
        .ok_or("expected an absolute SARIF file URI")?
        .bytes();
    let mut path = Vec::new();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let mut hex = || {
                bytes
                    .next()
                    .and_then(|b| char::from(b).to_digit(16))
                    .ok_or("invalid URI escape")
            };
            path.push(u8::try_from(hex()? * 16 + hex()?).map_err(|_| "invalid URI byte")?);
        } else {
            path.push(b);
        }
    }
    String::from_utf8(path).map_err(|_| "invalid SARIF path encoding".into())
}

impl Context<'_> {
    fn ty(&self) -> Result<Vec<Finding>> {
        let data: Sarif = decode(&self.run.stdout)?;
        let [run] = data.runs.as_slice() else {
            return Err("expected one SARIF run".into());
        };
        let driver = &run.tool.driver;
        if data.version != "2.1.0" || driver.name != "ty" || driver.version != self.job.version {
            return Err("incorrect ty SARIF identity".into());
        }
        let rules: BTreeSet<_> = driver.rules.iter().map(|r| &r.id).collect();
        run.results
            .iter()
            .map(|item| {
                if !rules.contains(&item.rule_id) {
                    return Err(format!("undeclared ty rule: {}", item.rule_id));
                }
                let [loc] = item.locations.as_slice() else {
                    return Err("expected one ty location".into());
                };
                let region = &loc.physical_location.region;
                let file = file_uri(&loc.physical_location.artifact_location.uri)?;
                let path = self.run.file(self.job, &file)?;
                let text = source(self.tree, &path)?;
                let start =
                    character_position(&text, region.start_line, region.start_column, false)?;
                let end = character_position(&text, region.end_line, region.end_column, false)?;
                Finding::new(
                    self.job,
                    path,
                    item.rule_id.clone(),
                    severity(&item.level)?,
                    item.message.text.clone(),
                )?
                .located(start, Some(end))
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct Oxlint {
    diagnostics: Vec<OxDiagnostic>,
    number_of_files: usize,
    number_of_rules: usize,
    threads_count: usize,
    start_time: f64,
}
#[derive(Deserialize)]
struct OxDiagnostic {
    filename: String,
    code: String,
    severity: String,
    message: String,
    labels: Vec<Label>,
    help: Option<String>,
}
#[derive(Deserialize)]
struct Label {
    span: Span,
}
#[derive(Deserialize)]
struct Span {
    offset: usize,
    length: usize,
    line: usize,
    column: usize,
}

impl Context<'_> {
    fn oxlint(&self) -> Result<Vec<Finding>> {
        let data: Oxlint = decode(&self.run.stdout)?;
        if data.number_of_files != self.job.files.len()
            || data.number_of_rules == 0
            || data.threads_count == 0
            || !data.start_time.is_finite()
            || data.start_time < 0.0
        {
            return Err("Oxlint selection or summary is incomplete".into());
        }
        // The committed tree is immutable. Keep at most one bounded source per job.
        let mut previous = None;
        data.diagnostics
            .into_iter()
            .map(|item| self.ox_diagnostic(item, &mut previous))
            .collect()
    }

    fn ox_diagnostic(
        &self,
        item: OxDiagnostic,
        previous: &mut Option<(String, String)>,
    ) -> Result<Finding> {
        let config = item.code == super::typescript::CONFIG_ERROR;
        let path = self.run.oxlint_file(self.job, &item.filename, config)?;
        let text = adjacent_source(previous, self.tree, &path)?;
        let level = severity(&item.severity)?;
        let mut message = item.message;
        if config && let Some(help) = item.help {
            message.push('\n');
            message.push_str(&help);
        }
        let finding = Finding::new(self.job, path, item.code, level, message)?;
        match item.labels.first() {
            Some(label) => label.span.locate(text, finding),
            None if config => Ok(finding),
            None => Err("missing Oxlint location".into()),
        }
    }
}

fn adjacent_source<'a>(
    previous: &'a mut Option<(String, String)>,
    tree: &Path,
    path: &str,
) -> Result<&'a str> {
    if previous.as_ref().is_none_or(|(name, _)| name != path) {
        *previous = Some((path.to_owned(), source(tree, path)?));
    }
    previous
        .as_ref()
        .map(|(_, text)| text.as_str())
        .ok_or_else(|| "missing source".into())
}

impl Span {
    fn locate(&self, text: &str, finding: Finding) -> Result<Finding> {
        let start = byte_position(text, self.offset)?;
        if start.line != self.line || start.column != self.column {
            return Err("Oxlint location conflicts with source".into());
        }
        let end = byte_position(
            text,
            self.offset.checked_add(self.length).ok_or("invalid span")?,
        )?;
        finding.located(start, Some(end))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EslintFile {
    file_path: String,
    messages: Vec<Eslint>,
    error_count: usize,
    warning_count: usize,
    fatal_error_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Eslint {
    rule_id: Option<String>,
    severity: u8,
    message: String,
    line: usize,
    column: usize,
    end_line: Option<usize>,
    end_column: Option<usize>,
    #[serde(default)]
    fatal: bool,
}

impl Context<'_> {
    fn eslint(&self) -> Result<Vec<Finding>> {
        let files: Vec<EslintFile> = decode(&self.run.stdout)?;
        let mut seen = BTreeSet::new();
        let mut results = Vec::new();
        for file in files {
            let path = self.run.file(self.job, &file.file_path)?;
            let errors = file.messages.iter().filter(|m| m.severity == 2).count();
            if !seen.insert(path.clone())
                || file.fatal_error_count != file.messages.iter().filter(|m| m.fatal).count()
                || file.error_count != errors
                || file.warning_count != file.messages.len() - errors
            {
                return Err("incomplete or inconsistent ESLint output".into());
            }
            let text = source(self.tree, &path)?;
            for diagnostic in file.messages {
                results.push(self.eslint_finding(&path, &text, diagnostic)?);
            }
        }
        if seen.len() != self.job.files.len() {
            return Err("missing ESLint results".into());
        }
        Ok(results)
    }

    fn eslint_finding(&self, path: &str, text: &str, d: Eslint) -> Result<Finding> {
        let (rule, level) = match (d.fatal, d.severity, d.rule_id) {
            (true, 2, None) => (ESLINT_PARSE.to_owned(), Severity::Error),
            (false, severity @ (1 | 2), Some(rule)) if rule != ESLINT_PARSE => (
                rule,
                if severity == 1 {
                    Severity::Warn
                } else {
                    Severity::Error
                },
            ),
            _ => return Err("ESLint could not complete analysis".into()),
        };
        let start = character_position(text, d.line, d.column, true)?;
        let end = match (d.end_line, d.end_column) {
            (Some(line), Some(column)) => Some(character_position(text, line, column, true)?),
            (None, None) => None,
            _ => return Err("partial ESLint location".into()),
        };
        Finding::new(self.job, path.into(), rule, level, d.message)?.located(start, end)
    }
}

const ESLINT_PARSE: &str = "eslint/parser-error";

/// These are failures to analyze the full input even if a policy maps them
/// to warnings. Keep their exact location separate from verified defects.
pub(super) fn incomplete(engine: Engine, rule: &str) -> bool {
    match engine {
        Engine::Eslint => rule == ESLINT_PARSE,
        Engine::Ruff => matches!(rule, "invalid-syntax" | "E902" | "E999"),
        Engine::Oxlint => matches!(rule, "typescript(TS2307)" | super::typescript::CONFIG_ERROR),
        Engine::Ty => matches!(
            rule,
            "invalid-syntax"
                | "syntax-error"
                | "import-not-found"
                | "unresolved-import"
                | "io-error"
        ),
        _ => false,
    }
}

fn failed(engine: Engine, findings: &[Finding]) -> bool {
    match engine {
        Engine::Ty | Engine::Ruff => !findings.is_empty(),
        _ => findings
            .iter()
            .any(|f| f.native_severity == Severity::Error),
    }
}
