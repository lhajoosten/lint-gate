//! Validate native dependency-cruiser module coverage and contract provenance.
use super::Result;
use super::evidence::Run;
use super::native::decode;
use super::plan::{Job, Severity};
use super::profile::CYCLES;
use super::report::Finding;
use crate::{Detail, architecture, policy::Mode};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

pub fn parse(job: &Job, run: &Run, tree: &Path) -> Result<Vec<Finding>> {
    let report: Value = decode(&run.stdout)?;
    let (findings, unresolved) =
        architecture::parse_value(&report, Mode::Strict, &tree.join(&job.root))
            .map_err(|d| d.message)?;
    let summary = &report["summary"];
    check_summary(job, run, summary, findings.len(), unresolved)?;
    if graph(job, &report)? != witnesses(&findings)? {
        return Err("dependency-cruiser summary disagrees with native edge verdicts".into());
    }
    findings
        .into_iter()
        .map(|finding| {
            let Detail::Architecture(detail) = finding.detail else {
                return Err("expected dependency-cruiser finding".into());
            };
            convert(job, detail)
        })
        .collect()
}

fn check_summary(
    job: &Job,
    run: &Run,
    summary: &Value,
    count: usize,
    unresolved: bool,
) -> Result<()> {
    // The pinned JSON reporter exits 0 even when it reports blocking violations.
    if run.exit_code != 0
        || unresolved
        || summary["environment"]["version"] != job.version
        || summary["error"].as_u64() != Some(count as u64)
        || ["warn", "info", "ignore"].iter().any(|k| summary[k] != 0)
        || !valid_summary(summary, count)
    {
        return Err("unresolved or inconsistent dependency-cruiser report".into());
    }
    check_environment(summary)?;
    check_rules(job, summary)
}

fn valid_summary(summary: &Value, count: usize) -> bool {
    summary["violations"].as_array().is_some_and(|violations| {
        violations.len() == count
            && violations.iter().all(|entry| {
                let kind = if entry["rule"]["name"] == CYCLES {
                    "cycle"
                } else {
                    "dependency"
                };
                entry["rule"]["severity"] == "error" && entry["type"] == kind
            })
    })
}

fn check_rules(job: &Job, summary: &Value) -> Result<()> {
    let config: Value = decode(&job.config)?;
    let expected = config["forbidden"]
        .as_array()
        .ok_or("missing generated rules")?;
    let actual = summary["ruleSetUsed"]["forbidden"]
        .as_array()
        .ok_or("missing native rules")?;
    if actual.len() != expected.len() {
        return Err("dependency-cruiser omitted required rules".into());
    }
    for (rule, used) in expected.iter().zip(actual) {
        if used["scope"] != "module"
            || rule["name"] != used["name"]
            || used["severity"] != "error"
            || rule["from"] != used["from"]
            || rule["to"] != used["to"]
        {
            return Err("unexpected dependency-cruiser contract".into());
        }
    }
    Ok(())
}

fn check_environment(summary: &Value) -> Result<()> {
    let environment = &summary["environment"];
    let supported = environment["transpilersFound"]
        .as_array()
        .is_some_and(|tools| {
            tools.iter().any(|tool| {
                tool["name"] == "typescript"
                    && tool["available"] == true
                    && tool["currentVersion"] == "typescript@7.1.2"
            })
        });
    if environment["nodeVersionFound"] != "v26.15.1"
        || environment
            .get("issues")
            .is_some_and(|issues| issues != &serde_json::json!([]))
        || !supported
        || summary["optionsUsed"]["tsPreCompilationDeps"] != true
        || summary["advisedExitCode"] != summary["error"]
    {
        return Err("unsupported dependency-cruiser runtime, type coverage or exit advice".into());
    }
    Ok(())
}

type Edges<'a> = BTreeSet<(&'a str, &'a str, &'a str)>;

// Each cycle is reported once, but its rule is attached to every participating
// dependency. Account for all native flags without reimplementing cycle analysis.
fn witnesses(findings: &[crate::Finding]) -> Result<Edges<'_>> {
    let mut edges = Edges::new();
    for finding in findings {
        let Detail::Architecture(detail) = &finding.detail else {
            return Err("expected dependency-cruiser finding".into());
        };
        let rule = detail
            .rule
            .strip_prefix("dependency-cruiser/")
            .ok_or("missing rule ID")?;
        let mut from = detail.path.as_str();
        if rule == CYCLES {
            for next in &detail.cycle {
                edges.insert((from, next.as_str(), rule));
                from = next;
            }
        } else {
            edges.insert((from, detail.target.as_str(), rule));
        }
    }
    Ok(edges)
}

fn graph<'a>(job: &Job, report: &'a Value) -> Result<Edges<'a>> {
    let modules = report["modules"].as_array().ok_or("missing graph")?;
    let mut files = BTreeSet::new();
    let mut core = BTreeSet::new();
    let mut referenced = BTreeSet::new();
    let mut errors = Edges::new();
    for module in modules {
        let (path, builtin) = module_kind(module)?;
        let inventory = if builtin { &mut core } else { &mut files };
        if !inventory.insert(path) {
            return Err("duplicate dependency-cruiser module".into());
        }
        for dep in module["dependencies"].as_array().ok_or("missing edges")? {
            dependency(job, path, dep, &mut referenced, &mut errors)?;
        }
    }
    if files != job.files.iter().map(String::as_str).collect()
        || !files.is_disjoint(&core)
        || core != referenced
    {
        return Err("graph omits selected modules or has inconsistent built-ins".into());
    }
    Ok(errors)
}

fn module_kind(module: &Value) -> Result<(&str, bool)> {
    let path = module["source"].as_str().ok_or("missing module name")?;
    if module["valid"] != true {
        return Err("unexpected module-level violation".into());
    }
    match module.get("coreModule") {
        None | Some(Value::Bool(false)) => Ok((path, false)),
        Some(Value::Bool(true)) if core_type(module)? => Ok((path, true)),
        _ => Err("invalid dependency-cruiser module classification".into()),
    }
}

fn core_type(value: &Value) -> Result<bool> {
    let types = value["dependencyTypes"]
        .as_array()
        .filter(|items| !items.is_empty() && items.iter().all(Value::is_string))
        .ok_or("missing dependency types")?;
    Ok(types.iter().any(|kind| kind == "core"))
}

fn dependency<'a>(
    job: &Job,
    from: &'a str,
    dep: &'a Value,
    referenced: &mut BTreeSet<&'a str>,
    errors: &mut Edges<'a>,
) -> Result<()> {
    let to = dep["resolved"].as_str().ok_or("unresolved graph target")?;
    let builtin = core_type(dep)?;
    if dep["coreModule"] != builtin || dep["followable"] != !builtin {
        return Err("inconsistent dependency-cruiser resolution flags".into());
    }
    if builtin {
        referenced.insert(to);
    } else if job
        .files
        .binary_search_by(|path| path.as_str().cmp(to))
        .is_err()
    {
        return Err("graph crosses the reviewed scope".into());
    }
    edge_rules(from, to, dep, builtin, errors)
}

fn edge_rules<'a>(
    from: &'a str,
    to: &'a str,
    dep: &'a Value,
    builtin: bool,
    errors: &mut Edges<'a>,
) -> Result<()> {
    let rules = match dep.get("rules") {
        None => &[][..],
        Some(value) => value.as_array().ok_or("invalid edge rule list")?.as_slice(),
    };
    if dep["valid"] != rules.is_empty() || (builtin && !rules.is_empty()) {
        return Err("inconsistent native edge verdict".into());
    }
    let mut cyclic = false;
    for rule in rules {
        let name = rule["name"].as_str().ok_or("missing edge rule")?;
        if rule["severity"] != "error" {
            return Err("unexpected edge severity".into());
        }
        cyclic |= name == CYCLES;
        errors.insert((from, to, name));
    }
    if dep["circular"] != cyclic {
        return Err("inconsistent native cycle flag".into());
    }
    Ok(())
}

fn convert(job: &Job, detail: architecture::Finding) -> Result<Finding> {
    let rule = detail
        .rule
        .strip_prefix("dependency-cruiser/")
        .ok_or("missing rule ID")?;
    let mut path = vec![detail.path.clone()];
    if rule == CYCLES {
        if detail.cycle.first() != Some(&detail.target) || detail.cycle.last() != Some(&detail.path)
        {
            return Err("incomplete dependency cycle".into());
        }
        path.extend(detail.cycle);
    } else {
        let edge = job
            .effective()?
            .denied
            .get(rule)
            .ok_or("unknown graph rule")?;
        if !detail.path.starts_with(&format!("{}/", edge.from))
            || !detail.target.starts_with(&format!("{}/", edge.to))
            || !detail.cycle.is_empty()
        {
            return Err("violation conflicts with declared dependency boundary".into());
        }
        path.push(detail.target);
    }
    let path: Vec<_> = path.iter().map(|s| job.relative(s)).collect();
    let mut finding = Finding::new(
        job,
        path[0].clone(),
        rule.into(),
        Severity::Error,
        format!("Forbidden import path {}", path.join(" -> ")),
    )?;
    finding.dependency_path = path;
    Ok(finding)
}
