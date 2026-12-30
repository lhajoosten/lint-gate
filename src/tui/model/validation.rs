use super::{Engine, Plan, Report, Source, Suite, invalid};
use crate::check::{Job, Test, digest, identifier};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io};

fn hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn hash(s: &str) -> bool {
    s.len() == 64 && hex(s)
}
fn revision(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && hex(s)
}
fn fingerprint(value: impl Serialize) -> io::Result<String> {
    Ok(digest(&serde_json::to_vec(&value)?))
}
impl Report {
    fn engine_outcomes(&self) -> io::Result<()> {
        let errors: BTreeSet<_> = self
            .findings
            .iter()
            .filter(|f| f.severity == "error")
            .map(|f| &f.job)
            .collect();
        for e in &self.engines {
            if e.status == "blocking" && !errors.contains(&e.id) {
                return Err(invalid("missing blocking finding"));
            }
        }
        Ok(())
    }

    pub(super) fn integrity(&self) -> io::Result<()> {
        if (self.status != "incomplete" || self.plan.is_some())
            && (!revision(&self.base) || !revision(&self.candidate) || !hash(&self.plan_sha256))
        {
            return Err(invalid("invalid revisions or plan digest"));
        }
        self.engine_outcomes()?;
        for suite in &self.tests {
            suite.validate(self)?;
        }
        if let Some(p) = &self.plan {
            validate_plan(p, self)?;
        }
        Ok(())
    }
}
fn validate_plan(p: &Plan, r: &Report) -> io::Result<()> {
    if p.schema != 1
        || p.base != r.base
        || p.candidate != r.candidate
        || p.jobs.len() != r.engines.len()
    {
        return Err(invalid("plan mismatch"));
    }
    validate_identity(p, r)?;
    for (j, e) in p.jobs.iter().zip(&r.engines) {
        e.matches_job(j)?;
    }
    validate_tests(p, r)
}
fn validate_identity(p: &Plan, r: &Report) -> io::Result<()> {
    if !hash(&p.runner_sha256) || !hash(&p.policy_sha256) || fingerprint(p)? != r.plan_sha256 {
        return Err(invalid("invalid plan identity or digest"));
    }
    if let Some(s) = &r.source
        && serde_json::to_value(p.source.mode)? != s.mode
    {
        return Err(invalid("source mode differs from plan"));
    }
    Ok(())
}
fn validate_tests(p: &Plan, r: &Report) -> io::Result<()> {
    if matches!(r.status.as_str(), "passed" | "blocking") && p.tests.len() != r.tests.len() {
        return Err(invalid("test plan mismatch"));
    }
    for t in &r.tests {
        if !p
            .tests
            .contains_key(&serde_json::from_value(serde_json::Value::String(
                t.suite.clone(),
            ))?)
        {
            return Err(invalid("unexpected suite"));
        }
    }
    Ok(())
}
impl Engine {
    pub(super) fn identity(&self) -> bool {
        identifier(&self.id)
            && !self.version.is_empty()
            && self.version.len() <= 128
            && self.files > 0
            && hash(&self.config_sha256)
            && hash(&self.scope_sha256)
            && serde_json::from_value::<crate::check::Engine>(self.engine.clone().into()).is_ok()
    }
    fn matches_job(&self, j: &Job<String>) -> io::Result<()> {
        if self.id != j.id
            || serde_json::to_value(j.engine)? != self.engine
            || self.version != j.version
            || self.tsrs_version != j.tsrs_version
        {
            return Err(invalid("job identity mismatch"));
        }
        self.inventory(j)?;
        if self.config_sha256 != j.config_sha256
            || digest(j.config.as_bytes()) != self.config_sha256
        {
            return Err(invalid("job configuration mismatch"));
        }
        if j.profile.is_none() && j.rules.is_empty() {
            return Err(invalid("missing rule map"));
        }
        Ok(())
    }
    fn inventory(&self, j: &Job<String>) -> io::Result<()> {
        if self.files != j.files.len()
            || j.files.iter().collect::<BTreeSet<_>>().len() != self.files
            || self.scope_sha256 != j.scope_sha256
            || fingerprint((&j.root, &j.files))? != self.scope_sha256
        {
            return Err(invalid("job inventory mismatch"));
        }
        Ok(())
    }
}

impl Source {
    pub(super) fn validate(&self, r: &Report) -> io::Result<()> {
        let c = self
            .comparison
            .as_ref()
            .ok_or_else(|| invalid("missing comparison"))?;
        if c["base_revision"] != r.base
            || c["candidate_revision"] != r.candidate
            || !matches!(self.mode.as_str(), "strict" | "baseline")
        {
            return Err(invalid("inconsistent source comparison"));
        }
        for f in &self.findings {
            let consistent = match (f["severity"].as_str(), f["status"].as_str()) {
                (Some("error"), Some("blocking")) | (Some("warn" | "pass"), Some("reported")) => {
                    true
                }
                (Some("error"), Some("baselined")) => self.mode == "baseline",
                _ => false,
            };
            if !consistent || !f["rule"].is_string() {
                return Err(invalid("invalid source finding"));
            }
        }
        Ok(())
    }
}
#[derive(Deserialize)]
struct Coverage {
    total: u64,
    covered: u64,
    minimum: u32,
    missed: Vec<serde_json::Value>,
}
impl Coverage {
    fn verdict(&self) -> io::Result<&'static str> {
        if self.minimum > 100
            || self.total.checked_sub(self.covered) != Some(self.missed.len() as u64)
        {
            return Err(invalid("invalid coverage totals"));
        }
        Ok(if self.total == 0 {
            "not_applicable"
        } else if u128::from(self.covered) * 100 < u128::from(self.total) * u128::from(self.minimum)
        {
            "blocking"
        } else {
            "passed"
        })
    }
}
impl Suite {
    fn validate(&self, r: &Report) -> io::Result<()> {
        let kind: Test = serde_json::from_value(self.suite.clone().into())?;
        let data = &self.report;
        if data["base"] != r.base || data["candidate"] != r.candidate {
            return Err(invalid("suite revisions differ"));
        }
        let errors = data["errors"]
            .as_array()
            .ok_or_else(|| invalid("missing suite errors"))?;
        let expected = if !errors.is_empty() {
            "incomplete"
        } else if kind == Test::Coverage {
            serde_json::from_value::<Coverage>(data.clone())?.verdict()?
        } else if data["failures"]
            .as_array()
            .ok_or_else(|| invalid("missing failures"))?
            .is_empty()
        {
            "passed"
        } else {
            "failed"
        };
        if data["status"] != expected {
            return Err(invalid("inconsistent suite outcome"));
        }
        Ok(())
    }
}
