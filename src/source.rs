//! Source revision verification. The caller must obtain the expected revisions
//! independently of the candidate. A Git parent list alone does not prove a merge.
use crate::github::repository::{is_object_id, output};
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
    /// Synthetic merge commit, with base and head as its ordered parents.
    #[arg(long)]
    candidate: String,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let result = output(root, args)?;
    if !result.status.success() {
        return Err("Source revision unavailable or merge could not be reproduced".into());
    }
    Ok(String::from_utf8(result.stdout)?.trim_end().to_owned())
}

fn verify(input: &Input) -> Result<()> {
    let Input {
        root,
        base,
        head,
        candidate,
    } = input;
    for revision in [base, head, candidate] {
        if !is_object_id(revision)
            || git(root, &["cat-file", "-t", revision])? != "commit"
        {
            return Err("Source requires three full commit IDs".into());
        }
    }
    if base == head || git(root, &["rev-parse", "--is-shallow-repository"])? != "false" {
        return Err("Source requires distinct revisions and full history".into());
    }
    let parents = git(root, &["show", "-s", "--format=%P", candidate])?;
    if parents != format!("{base} {head}") {
        return Err("Source merge parents disagree with the pull request".into());
    }
    let expected = git(root, &["merge-tree", "--write-tree", base, head])?;
    let actual = git(root, &["rev-parse", &format!("{candidate}^{{tree}}")])?;
    if !is_object_id(&expected) || actual != expected {
        return Err("Source candidate differs from the independently merged tree".into());
    }
    Ok(())
}

pub(crate) fn run(input: Input) -> Result<u8> {
    verify(&input)?;
    let report = committed_comparison(&input.root, &input.base, &input.candidate, None)?;
    let complete = report.comparison.as_ref().is_some_and(|comparison| {
        comparison.status == "complete" && comparison.base_diagnostics.is_empty()
    });
    let code = report_output(&report, OutputFormat::Json)?;
    if !complete {
        return Err("Source requires a complete base and candidate comparison".into());
    }
    Ok(code)
}
