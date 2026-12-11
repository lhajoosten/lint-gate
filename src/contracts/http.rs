use super::{
    Evidence, Report, identity,
    schema::{Schema, schema_equal},
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    scenarios: BTreeMap<String, Scenario>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    status: u16,
    media_type: String,
    discriminator: String,
    schema: Schema,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    scenario: String,
    status: u16,
    media_type: String,
    body: Value,
}

pub(super) fn evaluate(policy: Policy, value: Value, report: &mut Report) -> Result<(), String> {
    validate_policy(&policy)?;
    let evidence: Evidence<Response> =
        serde_json::from_value(value).map_err(|_| "invalid HTTP evidence")?;
    if evidence.revision != report.candidate {
        return Err("evidence revision does not match candidate".into());
    }
    let mut seen = BTreeSet::new();
    for result in evidence.results {
        let scenario = policy
            .scenarios
            .get(&result.scenario)
            .ok_or("unexpected HTTP scenario")?;
        if !seen.insert(result.scenario.clone()) {
            return Err("duplicate HTTP scenario result".into());
        }
        report.exercised.push(result.scenario.clone());
        compare(scenario, &result, report);
    }
    for name in policy.scenarios.keys() {
        if !seen.contains(name) {
            return Err(format!("missing HTTP scenario: {name}"));
        }
    }
    report.exercised.sort();
    Ok(())
}

fn validate_policy(policy: &Policy) -> Result<(), String> {
    if policy.scenarios.is_empty() {
        return Err("no HTTP scenarios declared".into());
    }
    for (name, scenario) in &policy.scenarios {
        if !identity(name)
            || !(400..600).contains(&scenario.status)
            || scenario.media_type.is_empty()
            || scenario
                .discriminator
                .split('.')
                .any(|part| !identity(part))
        {
            return Err("invalid HTTP scenario configuration".into());
        }
        scenario.schema.validate()?;
    }
    Ok(())
}

fn compare(expected: &Scenario, response: &Response, report: &mut Report) {
    let prefix = format!("scenario {}", response.scenario);
    if response.status != expected.status {
        report.failures.push(format!(
            "{prefix}: HTTP status expected {}",
            expected.status
        ));
    }
    let media = response.media_type.split(';').next().unwrap_or("").trim();
    if !media.eq_ignore_ascii_case(&expected.media_type) {
        report.failures.push(format!(
            "{prefix}: media type expected {}",
            expected.media_type
        ));
    }
    let mut path = Some(&response.body);
    for part in expected.discriminator.split('.') {
        path = path.and_then(|v| v.get(part));
    }
    if path.is_none_or(|value| value.as_str().is_none_or(|text| text.is_empty())) {
        report.failures.push(format!(
            "{prefix}: missing string discriminator $.{}",
            expected.discriminator
        ));
    }
    if let Some(status) = response.body.get("status") {
        if !schema_equal(status, &Value::from(response.status)) {
            report
                .failures
                .push(format!("{prefix}: $.status disagrees with HTTP status"));
        }
    }
    let mut fields = Vec::new();
    expected.schema.check(&response.body, "$", &mut fields);
    report.failures.extend(
        fields
            .into_iter()
            .map(|message| format!("{prefix}: {message}")),
    );
}
