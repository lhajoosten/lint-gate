//! Source revision verification. The caller must obtain the expected revisions
//! independently of the candidate. A Git parent list alone does not prove a merge.
use crate::github::repository::{self, is_object_id, output};
use crate::{OutputFormat, committed_comparison, report_output};
use clap::Args;
use std::error::Error;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Args)]
pub(crate) struct Input {
    /// Trusted Git object store with full history and a writable object directory.
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Exact target branch revision from trusted PR metadata.
    #[arg(long)]
    base: String,
    /// Exact pull request head. App status must use this revision.
    #[arg(long)]
    head: String,
    /// Optional provider candidate. Without one, create a deterministic comparison commit.
    #[arg(long)]
    candidate: Option<String>,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let result = output(root, args)?;
    if !result.status.success() {
        return Err("Source revision unavailable or merge could not be reproduced".into());
    }
    Ok(String::from_utf8(result.stdout)?.trim_end().to_owned())
}

fn expected_tree(root: &Path, base: &str, head: &str) -> Result<String> {
    for revision in [base, head] {
        if !is_object_id(revision) || git(root, &["cat-file", "-t", revision])? != "commit" {
            return Err("Source requires full commit IDs".into());
        }
    }
    if base == head || git(root, &["rev-parse", "--is-shallow-repository"])? != "false" {
        return Err("Source requires distinct revisions and full history".into());
    }
    let expected = git(root, &["merge-tree", "--write-tree", base, head])?;
    if !is_object_id(&expected) {
        return Err("Source merge tree is unavailable".into());
    }
    Ok(expected)
}

fn verify_candidate(
    root: &Path,
    candidate: &str,
    base: &str,
    head: &str,
    expected: &str,
) -> Result<()> {
    if !is_object_id(candidate) || git(root, &["cat-file", "-t", candidate])? != "commit" {
        return Err("Source candidate must be a full commit ID".into());
    }
    let parents = git(root, &["show", "-s", "--format=%P", candidate])?;
    if parents != format!("{base} {head}") {
        return Err("Source merge parents disagree with the pull request".into());
    }
    let actual = git(root, &["rev-parse", &format!("{candidate}^{{tree}}")])?;
    if actual != expected {
        return Err("Source candidate differs from the independently merged tree".into());
    }
    Ok(())
}

fn candidate(input: &Input) -> Result<String> {
    let Input {
        root,
        base,
        head,
        candidate,
    } = input;
    let expected = expected_tree(root, base, head)?;
    if let Some(candidate) = candidate {
        verify_candidate(root, candidate, base, head, &expected)?;
        return Ok(candidate.clone());
    }

    // Only the tree and parents are policy inputs. A fixed identity and timestamp
    // give repeat scans of the same revisions the same evidence commit.
    let result = repository::git(root)
        .env("GIT_AUTHOR_NAME", "Lint Gate")
        .env("GIT_AUTHOR_EMAIL", "lint-gate@example.invalid")
        .env("GIT_COMMITTER_NAME", "Lint Gate")
        .env("GIT_COMMITTER_EMAIL", "lint-gate@example.invalid")
        .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
        .args([
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &expected,
            "-p",
            base,
            "-p",
            head,
            "-m",
            "Lint Gate Source comparison",
        ])
        .output()?;
    let revision = String::from_utf8(result.stdout)?.trim_end().to_owned();
    if !result.status.success() || !is_object_id(&revision) {
        return Err("Source could not record the comparison tree".into());
    }
    Ok(revision)
}

pub(crate) fn run(input: Input) -> Result<u8> {
    let candidate = {
        let _merge = crate::timing::span("source_candidate");
        candidate(&input)?
    };
    let report = committed_comparison(
        &input.root,
        &input.base,
        &candidate,
        crate::ArchitectureInput::SourceTrees { protected: true },
    )?;
    let complete = report.comparison.as_ref().is_some_and(|comparison| {
        comparison.status == "complete" && comparison.base_diagnostics.is_empty()
    });
    let code = report_output(&report, OutputFormat::Json)?;
    if !complete || !report.diagnostics.is_empty() {
        return Err("Source requires a complete base and candidate comparison".into());
    }
    Ok(code)
}
