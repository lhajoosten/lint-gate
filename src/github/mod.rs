mod api;
pub mod app_report;
mod comment;
pub mod evidence;
pub mod gate;
pub mod publisher;
mod render;
pub(crate) mod repository;

use crate::comparison::Comparison;
use crate::{ConfigInput, Report, Settings, compare, scan, write_json};
use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const CHECK: &str = "lint-gate quality gate";

fn optional(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.is_empty())
}

fn env_path(key: &str) -> Result<PathBuf> {
    env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("{key} is required").into())
}

fn append(key: &str, text: &str) -> Result<()> {
    if let Some(path) = env::var_os(key).filter(|path| !path.is_empty()) {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(text.as_bytes())?;
    }
    Ok(())
}

fn is_sha(value: &str, size: usize) -> bool {
    value.len() == size
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn scan_action(comment: bool) -> u8 {
    let event = optional("GITHUB_EVENT_NAME").unwrap_or_default();
    let base = optional("LINT_GATE_PR_BASE");
    let pr = matches!(
        event.as_str(),
        "pull_request" | "pull_request_review" | "pull_request_review_comment"
    );
    let comparing = pr || base.is_some();
    match run_scan(&event, base.as_deref(), pr, comparing) {
        Ok(report) => {
            if comment && event == "pull_request" {
                comment::publish(&report);
            }
            report.status()
        }
        Err(error) => {
            let message = error.to_string();
            render::annotation("error", &message, None, None);
            let comparison = if comparing {
                "\n\n**Comparison unavailable.**"
            } else {
                ""
            };
            let detail = render::summary_text(&render::truncate(&message, 500));
            if let Err(error) = append(
                "GITHUB_STEP_SUMMARY",
                &format!("## {CHECK}\n\nOutcome: **analysis failed**{comparison}\n\n{detail}\n"),
            ) {
                eprintln!("lint-gate: {error}");
            }
            2
        }
    }
}

fn run_scan(event: &str, base: Option<&str>, pr: bool, comparing: bool) -> Result<Report> {
    let workspace = fs::canonicalize(env_path("GITHUB_WORKSPACE")?)?;
    let repository = repository::path_within(&workspace)?;
    let runner_temp = env_path("RUNNER_TEMP")?;
    let temporary = tempfile::Builder::new()
        .prefix("lint-gate-policy-")
        .tempdir_in(&runner_temp)?;
    let policy =
        repository::trusted_policy(&workspace, &repository, temporary.path(), event, base, pr)?;
    let settings = Settings {
        input: ConfigInput {
            root: repository.clone(),
            config: Some(policy),
        },
        baseline: None,
    };
    let (report, base_error) =
        scan_candidate(settings, &repository, temporary.path(), base, comparing);
    let status = report.status();
    let output = persist_report(&runner_temp, &report)?;
    append("GITHUB_OUTPUT", &format!("report={}\n", output.display()))?;
    render::report(
        &report,
        status,
        repository.strip_prefix(&workspace)?,
        base_error.as_deref(),
    )?;
    append("GITHUB_OUTPUT", &format!("outcome={status}\n"))?;
    Ok(report)
}

fn scan_candidate(
    settings: Settings,
    repository: &Path,
    temporary: &Path,
    base: Option<&str>,
    comparing: bool,
) -> (Report, Option<String>) {
    let mut report = Report::new();
    let mut base_error = None;
    if comparing {
        let mut comparison = Comparison::new(
            base.filter(|sha| repository::is_object_id(sha))
                .map(str::to_owned),
            repository::candidate_revision(repository),
        );
        let base_root = temporary.join("base");
        let available = match repository::materialize_base(repository, base, &base_root) {
            Ok(()) => Some(base_root.as_path()),
            Err(error) => {
                base_error = Some(error.to_string());
                None
            }
        };
        if let Err(diagnostic) = compare(
            settings,
            true,
            available,
            crate::ArchitectureInput::Candidate(None),
            &mut comparison,
            &mut report,
        ) {
            comparison.unavailable("candidate_analysis_failed");
            report.diagnostics.push(diagnostic);
        }
        report.comparison = Some(comparison);
    } else if let Err(diagnostic) = scan(&settings, &[], &mut report, false, true) {
        report.diagnostics.push(diagnostic);
    }
    (report, base_error)
}

fn persist_report(runner_temp: &Path, report: &Report) -> Result<PathBuf> {
    let mut output = tempfile::Builder::new()
        .prefix("lint-gate-report-")
        .suffix(".json")
        .tempfile_in(runner_temp)?;
    write_json(&mut output, report)?;
    let (_, output) = output.keep()?;
    Ok(output)
}

pub fn coverage_action() -> u8 {
    match run_coverage_action() {
        Ok(code) => code,
        Err(error) => {
            render::annotation("error", &error.to_string(), None, None);
            2
        }
    }
}

fn run_coverage_action() -> Result<u8> {
    let workspace = fs::canonicalize(env_path("GITHUB_WORKSPACE")?)?;
    let repository = repository::path_within(&workspace)?;
    let base = env::var("LINT_GATE_COVERAGE_BASE")?;
    let candidate = env::var("LINT_GATE_COVERAGE_CANDIDATE")?;
    validate_coverage_checkout(&repository, &base, &candidate)?;
    let evidence = env::var("LINT_GATE_COVERAGE_EVIDENCE_REVISION")?;
    let lcov = env_path("LINT_GATE_COVERAGE_LCOV")?;
    let prefix = optional("LINT_GATE_COVERAGE_PREFIX").unwrap_or_default();
    let (report, code) =
        crate::coverage::calculate(&repository, &base, &candidate, &evidence, &lcov, &prefix);
    persist_coverage_report(&report)?;
    render_coverage_report(&report, repository.strip_prefix(&workspace)?)?;
    Ok(code)
}

fn validate_coverage_checkout(repository: &Path, base: &str, candidate: &str) -> Result<()> {
    if optional("GITHUB_EVENT_NAME").as_deref() == Some("pull_request_target") {
        return Err("use the pull_request event for candidate coverage analysis".into());
    }
    if optional("GITHUB_EVENT_NAME").as_deref() == Some("pull_request")
        && optional("LINT_GATE_PR_BASE").as_deref() != Some(base)
    {
        return Err("coverage base must equal the pull request base SHA".into());
    }
    let head = repository::output(repository, &["rev-parse", "--verify", "HEAD"])?;
    if !head.status.success() || head.stdout.strip_suffix(b"\n") != Some(candidate.as_bytes()) {
        return Err("coverage candidate must equal the checked-out HEAD".into());
    }
    Ok(())
}

fn persist_coverage_report(report: &crate::coverage::Report) -> Result<()> {
    let runner_temp = env_path("RUNNER_TEMP")?;
    let mut file = tempfile::Builder::new()
        .prefix("lint-gate-coverage-")
        .suffix(".json")
        .tempfile_in(runner_temp)?;
    write_json(&mut file, report)?;
    let (_, file) = file.keep()?;
    append("GITHUB_OUTPUT", &format!("report={}\n", file.display()))?;
    Ok(())
}

fn render_coverage_report(report: &crate::coverage::Report, repo: &Path) -> Result<()> {
    for item in report.missed.iter().take(50) {
        let path = repo.join(&item.path).to_string_lossy().into_owned();
        render::annotation(
            "warning",
            "Changed line was not covered",
            Some(&path),
            Some(crate::model::Position {
                line: item.line,
                column: 1,
            }),
        );
    }
    for error in &report.errors {
        render::annotation("error", error, None, None);
    }
    let mut summary = format!(
        "## Changed-line coverage\n\nOutcome: **{}**; covered {}/{} (minimum {}%).\n",
        report.status,
        report.covered,
        report.total,
        report
            .minimum
            .map_or_else(|| "unavailable".into(), |n| n.to_string())
    );
    if !report.excluded.is_empty() {
        summary.push_str("\nExcluded changed files:\n");
        for path in report.excluded.iter().take(50) {
            summary.push_str(&format!(
                "- {}\n",
                render::summary_text(&render::truncate(path, 300))
            ));
        }
        if report.excluded.len() > 50 {
            summary.push_str("- Additional excluded files are in the report.\n");
        }
    }
    append("GITHUB_STEP_SUMMARY", &summary)?;
    Ok(())
}
