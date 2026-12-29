mod adapters;
mod http;
mod schema;

use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Validate consumer-produced HTTP error response examples.
    HttpContract(Arguments),
    /// Validate outcomes of a shared adapter contract suite.
    AdapterContract(Arguments),
}

#[derive(Args)]
pub(crate) struct Arguments {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    base: String,
    #[arg(long)]
    candidate: String,
    #[arg(long)]
    evidence: PathBuf,
}

#[derive(Serialize)]
pub(crate) struct Report {
    status: &'static str,
    base: String,
    candidate: String,
    exercised: Vec<String>,
    failures: Vec<String>,
    errors: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence<T> {
    revision: String,
    results: Vec<T>,
}

fn load<T: serde::de::DeserializeOwned>(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &Path,
    policy_path: &str,
) -> Result<(T, serde_json::Value), String> {
    crate::coverage::validate_revisions(root, base, candidate, candidate)?;
    let policy = crate::coverage::blob(root, base, policy_path, MAX_BYTES)?;
    let policy = serde_json::from_slice(&policy).map_err(|_| "trusted policy is invalid JSON")?;
    let evidence = crate::policy::bounded_read(evidence, MAX_BYTES)
        .map_err(|_| "cannot read evidence")?
        .ok_or("evidence exceeds size limit")?;
    let evidence = serde_json::from_slice(&evidence).map_err(|_| "evidence is invalid JSON")?;
    Ok((policy, evidence))
}

fn identity(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

fn evaluate_report<T>(
    arguments: &Arguments,
    policy_path: &str,
    evaluate: impl FnOnce(T, serde_json::Value, &mut Report) -> Result<(), String>,
) -> (Report, u8)
where
    T: serde::de::DeserializeOwned,
{
    let Arguments {
        root,
        base,
        candidate,
        evidence,
    } = arguments;
    let mut result = Report {
        status: "passed",
        base: base.clone(),
        candidate: candidate.clone(),
        exercised: Vec::new(),
        failures: Vec::new(),
        errors: Vec::new(),
    };
    let outcome = load(root, base, candidate, evidence, policy_path)
        .and_then(|(policy, evidence)| evaluate(policy, evidence, &mut result));
    let code = match outcome {
        Err(error) => {
            result.status = "incomplete";
            result.errors.push(error);
            2
        }
        Ok(()) if !result.failures.is_empty() => {
            result.status = "failed";
            1
        }
        Ok(()) => 0,
    };
    (result, code)
}

pub(crate) fn validate_required(bytes: &[u8], http: bool) -> Result<(), String> {
    let invalid = |error: serde_json::Error| format!("invalid required contract: {error}");
    if http {
        http::validate_policy(&serde_json::from_slice(bytes).map_err(invalid)?)
    } else {
        adapters::validate_policy(&serde_json::from_slice(bytes).map_err(invalid)?).map(|_| ())
    }
}

pub(crate) fn calculate(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &Path,
    http: bool,
) -> (Report, u8) {
    let args = Arguments {
        root: root.into(),
        base: base.into(),
        candidate: candidate.into(),
        evidence: evidence.into(),
    };
    evaluate(if http {
        Command::HttpContract(args)
    } else {
        Command::AdapterContract(args)
    })
}

pub(crate) fn run(command: Command) -> io::Result<u8> {
    let (result, code) = evaluate(command);
    serde_json::to_writer_pretty(io::stdout().lock(), &result)?;
    writeln!(io::stdout().lock())?;
    Ok(code)
}

fn evaluate(command: Command) -> (Report, u8) {
    match command {
        Command::HttpContract(arguments) => {
            evaluate_report(&arguments, ".lint-gate/http-contract.json", http::evaluate)
        }
        Command::AdapterContract(arguments) => evaluate_report(
            &arguments,
            ".lint-gate/adapter-contract.json",
            adapters::evaluate,
        ),
    }
}
