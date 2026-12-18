use super::{
    Result, append, comment, env_path, optional, persist_report, render, render_coverage_report,
    repository,
};
use crate::{
    ConfigInput, CoverageInput, Report, Settings, compare, comparison::Comparison, coverage,
    write_json,
};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
pub(crate) struct Verdict {
    pub status: &'static str,
    pub source: &'static str,
    pub coverage: coverage::Report,
    #[serde(skip)]
    pub code: u8,
}

pub(crate) fn run(input: CoverageInput, github: bool, publish: bool) -> Result<u8> {
    if github {
        validate_pr(&input)?;
    }
    let mut report = source(&input)?;
    let (coverage, code) = coverage::calculate(
        &input.root,
        &input.base,
        &input.candidate,
        &input.evidence_revision,
        &input.lcov,
        &input.source_prefix,
    );
    // Exit codes are ordered by severity. Incomplete evidence must dominate a violation.
    let source = report.status();
    let code = source.max(code);
    let labels = ["passed", "blocking", "incomplete"];
    let gate = Verdict {
        code,
        source: labels[usize::from(source)],
        status: labels[usize::from(code)],
        coverage,
    };
    if code != 0
        && let Some(comparison) = &mut report.comparison
    {
        comparison.baseline_advice = None;
    }
    report.gate = Some(gate);
    if github {
        actions(&report, source, publish)?;
    } else {
        write_json(std::io::stdout().lock(), &report)?;
    }
    Ok(code)
}

fn validate_pr(input: &CoverageInput) -> Result<()> {
    if optional("GITHUB_EVENT_NAME").as_deref() != Some("pull_request")
        || optional("LINT_GATE_PR_BASE").as_ref() != Some(&input.base)
        || optional("GITHUB_SHA").as_ref() != Some(&input.candidate)
        || (repository::candidate_revision(&input.root).as_ref() != Some(&input.candidate)
            && dependency_checkout(input).is_none())
    {
        return Err(
            "gate requires the current PR base and a clean checkout of the PR merge SHA".into(),
        );
    }
    Ok(())
}

// Resolve installed packages only against the exact, clean candidate. Keep tree-sitter
// scans on committed blobs, so packages never become extra source findings.
fn dependency_checkout(input: &CoverageInput) -> Option<&Path> {
    let packages = input.root.join("node_modules");
    if !packages.is_dir() || packages.is_symlink() {
        return None;
    }
    let head = repository::output(&input.root, &["rev-parse", "--verify", "HEAD"]).ok()?;
    if !head.status.success() || head.stdout.strip_suffix(b"\n") != Some(input.candidate.as_bytes())
    {
        return None;
    }
    let status = repository::output(
        &input.root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
        ],
    )
    .ok()?;
    let clean = status.stdout.split(|byte| *byte == 0).all(|entry| {
        entry.is_empty()
            || entry.starts_with(b"!! node_modules/")
            || entry.starts_with(b"?? node_modules/")
    });
    (status.status.success() && clean).then_some(input.root.as_path())
}

fn source(input: &CoverageInput) -> Result<Report> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().join("base");
    let root = temp.path().join("candidate");
    repository::copy_policy(&input.root, &input.base, temp.path())?;
    repository::materialize_base(&input.root, Some(&input.base), &base)?;
    repository::materialize_base(&input.root, Some(&input.candidate), &root)?;
    let settings = Settings {
        input: ConfigInput {
            root,
            config: Some(temp.path().join(crate::policy::CONFIG_FILE)),
        },
        baseline: None,
    };
    let mut report = Report::new();
    let mut comparison = Comparison::new(Some(input.base.clone()), Some(input.candidate.clone()));
    if let Err(error) = compare(
        settings,
        true,
        Some(&base),
        dependency_checkout(input),
        &mut comparison,
        &mut report,
    ) {
        comparison.unavailable("candidate_analysis_failed");
        report.diagnostics.push(error);
    }
    report.comparison = Some(comparison);
    Ok(report)
}

fn actions(report: &Report, source: u8, publish: bool) -> Result<()> {
    let gate = report.gate.as_ref().ok_or("missing gate result")?;
    let output = persist_report(&env_path("RUNNER_TEMP")?, report)?;
    append(
        "GITHUB_OUTPUT",
        &format!("report={}\noutcome={}\n", output.display(), gate.code),
    )?;
    append(
        "GITHUB_STEP_SUMMARY",
        &format!(
            "## Combined quality gate · {}\n\nSource **{}** · Changed-line coverage **{}**\n\n",
            gate.status, gate.source, gate.coverage.status
        ),
    )?;
    render::report(report, source, Path::new(""), None)?;
    render_coverage_report(&gate.coverage, Path::new(""))?;
    if publish {
        comment::publish(report);
    }
    Ok(())
}
