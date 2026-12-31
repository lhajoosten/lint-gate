//! Provider-neutral gate. Candidate code and compilers stay outside the verifier.
mod cargo;
mod evidence;
mod graph;
mod import_linter;
mod manifest;
mod native;
mod plan;
#[cfg(feature = "tui")]
pub(crate) use plan::{Job, Plan, Test};
mod profile;
mod report;
mod type_coverage;
mod typescript;

use crate::{ArchitectureInput, committed::Pair, materialized_comparison, write_json};
use clap::Args;
use ring::digest::{SHA256, digest as hash};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;

type Result<T> = std::result::Result<T, String>;

#[derive(Args)]
pub(crate) struct Input {
    /// Trusted Git object store. The worktree is never used for policy or evidence.
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Full commit from protected base metadata.
    #[arg(long)]
    base: String,
    /// Full commit under test. Must descend from the base.
    #[arg(long)]
    candidate: String,
    /// Offline evidence from the isolated runner.
    #[arg(long, conflicts_with = "plan")]
    evidence: Option<PathBuf>,
    /// Detached, raw Ed25519 signature from the trusted evidence broker.
    #[arg(long, conflicts_with = "plan")]
    signature: Option<PathBuf>,
    /// Only preview the trusted, expanded plan. This does not issue a gate verdict.
    #[arg(long)]
    plan: bool,
    /// Include the reviewed effective plan in the gate report.
    #[arg(long, conflicts_with = "plan")]
    explain: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Engine {
    Ruff,
    Ty,
    Oxlint,
    Eslint,
    Clippy,
    ImportLinter,
    DependencyCruiser,
    CargoMetadata,
}

impl Engine {
    fn version(self) -> &'static str {
        match self {
            Self::Ruff => "0.17.7",
            Self::Ty => "1.4.0",
            Self::Oxlint => "1.98.0",
            Self::Eslint => "10.0.0",
            Self::Clippy => "0.1.101",
            Self::ImportLinter => "2.18",
            Self::DependencyCruiser => "18.9.1",
            Self::CargoMetadata => "1.101.0",
        }
    }

    fn accepts(self, path: &str) -> bool {
        let name = std::path::Path::new(path);
        let extension = name
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match self {
            Self::Ruff | Self::Ty | Self::ImportLinter => matches!(extension, "py" | "pyi"),
            Self::Oxlint | Self::Eslint | Self::DependencyCruiser => matches!(
                extension,
                "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
            ),
            Self::Clippy => extension == "rs",
            Self::CargoMetadata => name.file_name().is_some_and(|s| s == "Cargo.toml"),
        }
    }
}

pub(crate) fn identifier(value: &str) -> bool {
    (1..=48).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphabetic()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

fn hex<const N: usize>(text: &str) -> Result<[u8; N]> {
    if text.len() != N * 2 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("expected {N} hexadecimal bytes"));
    }
    let mut bytes = [0; N];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(|_| "invalid hex")?;
    }
    Ok(bytes)
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for byte in hash(&SHA256, bytes).as_ref() {
        write!(result, "{byte:02x}").expect("writing to a String");
    }
    result
}

pub(crate) fn run(input: Input) -> io::Result<u8> {
    let mut report = report::Report::new(&input);
    let result = prepare(&input, &mut report);
    if let Err(message) = result {
        report.fail(message);
    }
    write_json(io::stdout().lock(), &report)?;
    Ok(report.code)
}

fn prepare(input: &Input, report: &mut report::Report) -> Result<()> {
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let planning = crate::timing::span("trusted_plan");
    crate::coverage::validate_revisions(
        &input.root,
        &input.base,
        &input.candidate,
        &input.candidate,
    )?;
    let trees = Pair::load(&input.root, &input.base, &input.candidate)?;
    let plan = plan::compile(&input.root, &trees, temp.path())?;
    report.requirements(&plan, input.plan);
    report.plan_sha256 = digest(&serde_json::to_vec(&plan).map_err(|e| e.to_string())?);
    drop(planning);
    if input.plan {
        report.plan = Some(plan);
        report.status = "preview";
        return Ok(());
    }
    let checked = verify(input, report, &temp, &plan, &trees);
    if input.explain {
        report.plan = Some(plan);
    }
    checked
}

fn verify(
    input: &Input,
    report: &mut report::Report,
    temp: &tempfile::TempDir,
    plan: &plan::Plan,
    trees: &Pair,
) -> Result<()> {
    let analysis = crate::timing::span("committed_comparison");
    let source = materialized_comparison(
        &input.root,
        trees,
        ArchitectureInput::SourceTrees { protected: false },
        temp,
    )
    .map_err(|e| e.to_string())?;
    report.source(source);
    drop(analysis);
    let _verification = crate::timing::span("evidence_verification");
    evidence::read(input, plan, &report.plan_sha256)
        .and_then(|bundle| report.verify(input, &temp.path().join("candidate"), plan, bundle))
}
