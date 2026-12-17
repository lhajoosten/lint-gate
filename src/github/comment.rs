use super::api::{Error, GitHub, Result};
use super::{is_sha, optional, render};
use crate::Report;
use serde_json::{Value, json};

const MARKER: &str = "<!-- lint-gate:workflow-summary:v1 -->";

pub(super) fn publish(report: &Report) {
    let Err(error) = update(report) else {
        return;
    };
    let message = match error {
        Error::Skip(reason) => {
            println!("Skipped PR comment. {reason}");
            return;
        }
        Error::Status { status, .. } => {
            format!("GitHub returned HTTP {status}. Check pull-requests write permission.")
        }
        Error::Network => "GitHub could not be reached.".into(),
        _ => "Check the GitHub workflow environment and token.".into(),
    };
    render::annotation(
        "warning",
        &format!("Could not publish the PR summary. {message}"),
        None,
        None,
    );
}

fn required(name: &str) -> Result<String> {
    optional(name).ok_or(Error::Metadata)
}

fn number(name: &str) -> Result<u64> {
    required(name)?.parse().map_err(|_| Error::Metadata)
}

fn pull_number() -> Result<u64> {
    required("GITHUB_REF")?
        .strip_prefix("refs/pull/")
        .and_then(|s| s.strip_suffix("/merge"))
        .and_then(|s| s.parse().ok())
        .ok_or(Error::Metadata)
}

fn is_current(report: &Report, pr: &Value) -> Result<bool> {
    let comparison = report.comparison.as_ref().ok_or(Error::Metadata)?;
    let revision = required("GITHUB_SHA")?;
    let id = number("GITHUB_REPOSITORY_ID")?;
    Ok(is_sha(&revision, 40)
        && comparison.candidate_revision.as_ref() == Some(&revision)
        && pr["state"] == "open"
        && pr["merge_commit_sha"] == revision
        && pr["base"]["sha"].as_str() == comparison.base_revision.as_deref()
        && pr["head"]["repo"]["id"] == id
        && pr["base"]["repo"]["id"] == id)
}

fn is_summary(item: &&Value) -> bool {
    item["user"]["login"] == "github-actions[bot]"
        && item["user"]["type"] == "Bot"
        && item["body"]
            .as_str()
            .is_some_and(|body| body.starts_with(MARKER))
}

fn details(repository: &str) -> Result<String> {
    let run = number("GITHUB_RUN_ID")?;
    let attempt = number("GITHUB_RUN_ATTEMPT")?;
    Ok(format!(
        "{}/{repository}/actions/runs/{run}/attempts/{attempt}",
        required("GITHUB_SERVER_URL")?
    ))
}

fn update(report: &Report) -> Result<()> {
    let repository = required("GITHUB_REPOSITORY")?;
    let details = details(&repository)?;
    let number = pull_number()?;
    let api = GitHub::new(
        &required("GITHUB_API_URL")?,
        &repository,
        required("GITHUB_TOKEN")?,
    );
    let path = format!("/issues/{number}/comments");
    let existing = api.pages(&path, "comments")?;
    let target = existing.iter().find(is_summary);
    let pr: Value = api.json(&format!("/pulls/{number}"))?;
    if !is_current(report, &pr)? {
        return Err(Error::skip(
            "The checkout is dirty, stale or not an open same-repository PR.",
        ));
    }
    let payload = json!({"body": format!("{MARKER}\n{}", render::comment(report, &details))});
    write_summary(&api, &path, target, &payload)
}

fn write_summary(api: &GitHub, path: &str, target: Option<&Value>, payload: &Value) -> Result<()> {
    if let Some(item) = target {
        let id = item["id"].as_u64().ok_or(Error::Metadata)?;
        api.send::<Value>(&format!("/issues/comments/{id}"), "PATCH", Some(payload))?;
    } else {
        api.send::<Value>(path, "POST", Some(payload))?;
    }
    Ok(())
}
