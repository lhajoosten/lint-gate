use super::{Evidence, Report, identity, schema::schema_equal};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    port: String,
    adapters: Vec<String>,
    scenarios: BTreeMap<String, Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultRecord {
    adapter: String,
    scenario: String,
    outcome: Value,
    #[serde(default)]
    skipped: bool,
}

pub(super) fn evaluate(policy: Policy, value: Value, report: &mut Report) -> Result<(), String> {
    let adapters = validate_policy(&policy)?;
    let evidence: Evidence<ResultRecord> =
        serde_json::from_value(value).map_err(|_| "invalid adapter evidence")?;
    if evidence.revision != report.candidate {
        return Err("evidence revision does not match candidate".into());
    }
    let mut seen = BTreeSet::new();
    for item in evidence.results {
        let expected = policy
            .scenarios
            .get(&item.scenario)
            .ok_or("unexpected adapter scenario")?;
        if !adapters.contains(&item.adapter) {
            return Err("unexpected adapter in evidence".into());
        }
        if !seen.insert((item.adapter.clone(), item.scenario.clone())) {
            return Err("duplicate adapter scenario result".into());
        }
        record_result(&item, expected, report)?;
    }
    for adapter in &adapters {
        for scenario in policy.scenarios.keys() {
            if !seen.contains(&((*adapter).clone(), scenario.clone())) {
                return Err(format!("missing adapter {adapter} scenario {scenario}"));
            }
        }
    }
    report.exercised.sort();
    Ok(())
}

pub(super) fn validate_policy(policy: &Policy) -> Result<BTreeSet<&String>, String> {
    if !identity(&policy.port) || policy.adapters.is_empty() || policy.scenarios.is_empty() {
        return Err("invalid adapter contract inventory".into());
    }
    let adapters: BTreeSet<_> = policy.adapters.iter().collect();
    if adapters.len() != policy.adapters.len()
        || adapters.iter().any(|name| !identity(name))
        || policy.scenarios.keys().any(|name| !identity(name))
    {
        return Err("invalid or duplicate adapter contract identifiers".into());
    }
    Ok(adapters)
}

fn record_result(item: &ResultRecord, expected: &Value, report: &mut Report) -> Result<(), String> {
    if item.skipped {
        return Err(format!(
            "skipped adapter {} scenario {}",
            item.adapter, item.scenario
        ));
    }
    report
        .exercised
        .push(format!("{} / {}", item.adapter, item.scenario));
    if !schema_equal(&item.outcome, expected) {
        report.failures.push(format!(
            "adapter {} scenario {}: outcome differs from contract",
            item.adapter, item.scenario
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Report, ResultRecord, record_result};
    use serde_json::json;

    #[test]
    fn adapter_outcomes_compare_numeric_values_recursively() {
        let mut report = Report {
            status: "passed",
            base: String::new(),
            candidate: String::new(),
            exercised: Vec::new(),
            failures: Vec::new(),
            errors: Vec::new(),
        };
        let mut result = ResultRecord {
            adapter: "memory".into(),
            scenario: "count".into(),
            outcome: json!({"counts": [1.0, 2.0]}),
            skipped: false,
        };
        let expected = json!({"counts": [1, 2]});
        record_result(&result, &expected, &mut report).unwrap();
        assert!(report.failures.is_empty());
        result.outcome = json!({"counts": [1.0, 2.5]});
        record_result(&result, &expected, &mut report).unwrap();
        assert_eq!(report.failures.len(), 1);
    }
}
