use super::api::{Error, GitHub, Result};
use super::{is_sha, optional, render};
use crate::Report;
use crate::discussion::{Delivery, Discussion};
use serde_json::{Value, json};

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
    required(name)?
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(Error::Metadata)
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

fn owned(item: &Value) -> Option<(u64, &str)> {
    if item["user"]["login"] != "github-actions[bot]" || item["user"]["type"] != "Bot" {
        return None;
    }
    Some((item["id"].as_u64().unwrap_or(0), item["body"].as_str()?))
}

fn update(report: &Report) -> Result<()> {
    let repository = required("GITHUB_REPOSITORY")?;
    let pull = pull_number()?;
    let api = GitHub::new(
        &required("GITHUB_API_URL")?,
        &repository,
        required("GITHUB_TOKEN")?,
    );
    let path = format!("/issues/{pull}/comments");
    let existing = api.pages(&path, "comments")?;
    let pr: Value = api.json(&format!("/pulls/{pull}"))?;
    if !is_current(report, &pr)? {
        return Err(Error::skip(
            "The checkout is dirty, stale or not an open same-repository PR.",
        ));
    }
    let (key, body) = summary(report, &repository, &pr)?;
    let delivery = key.reconcile(existing.iter().filter_map(owned), &body);
    write_summary(&api, &path, delivery, &json!({"body": body}))
}

fn summary(report: &Report, repository: &str, pr: &Value) -> Result<(Discussion, String)> {
    let run = number("GITHUB_RUN_ID")?;
    let attempt = number("GITHUB_RUN_ATTEMPT")?;
    let head = pr["head"]["sha"]
        .as_str()
        .filter(|s| is_sha(s, 40))
        .ok_or(Error::Metadata)?;
    let base = pr["base"]["sha"]
        .as_str()
        .filter(|s| is_sha(s, 40))
        .ok_or(Error::Metadata)?;
    let tested = required("GITHUB_SHA")?;
    let key = Discussion::new("github", &run.to_string(), head, base, &tested, attempt)
        .ok_or(Error::Metadata)?;
    let details = format!(
        "{}/{repository}/actions/runs/{run}/attempts/{attempt}",
        required("GITHUB_SERVER_URL")?
    );
    let summary = render::comment(report, &details);
    let action = [
        "No action required for this scan.",
        "Fix the blocking findings and rerun.",
        "Check the scan diagnostics and restore required evidence.",
    ][usize::from(report.status())];
    let body = key.render(&format!("{summary}\n\nRun {run} · attempt {attempt} · head `{head}` · tested merge `{tested}` against `{base}`.\n\n{action}"));
    Ok((key, body))
}

fn write_summary(api: &GitHub, path: &str, delivery: Delivery, payload: &Value) -> Result<()> {
    match delivery {
        Delivery::Create => api.send::<Value>(path, "POST", Some(payload))?,
        Delivery::Replace(id) => {
            api.send::<Value>(&format!("/issues/comments/{id}"), "PATCH", Some(payload))?
        }
        Delivery::Unchanged => return Ok(()),
        Delivery::Conflict => {
            return Err(Error::skip(
                "Ambiguous run discussion or mismatched revisions.",
            ));
        }
    };
    Ok(())
}
