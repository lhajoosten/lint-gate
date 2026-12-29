//! Only the trusted broker can attest that all required commands finished for this plan.
//! Verify bytes before deserializing. No private key or command interpreter lives here.
use super::plan::{Job, Plan, Test};
use super::{Engine, Input, Result};
use crate::policy::bounded_read;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const MAX_BUNDLE: u64 = 32 * 1024 * 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    schema: u32,
    base: String,
    candidate: String,
    runner_sha256: String,
    plan_sha256: String,
    runs: Vec<Run>,
    tests: Vec<Suite>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub id: String,
    engine: Engine,
    version: String,
    config_sha256: String,
    scope_sha256: String,
    elapsed_ms: u64,
    pub exit_code: i32,
    /// The absolute, isolated working directory for this job, used to strip tool prefixes.
    pub workspace: String,
    pub stdout: String,
    /// Exact Cargo metadata --no-deps output, required only for Clippy.
    pub cargo_inventory: Option<String>,
    typescript: Option<super::typescript::Inspection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    pub suite: Test,
    policy_sha256: String,
    pub evidence: String,
}

pub struct Inputs {
    pub runs: BTreeMap<String, Run>,
    pub tests: BTreeMap<Test, Suite>,
}

fn read_file(path: Option<&Path>, limit: u64, name: &str) -> Result<Vec<u8>> {
    let path = path.ok_or_else(|| format!("required {name} missing"))?;
    bounded_read(path, limit)
        .map_err(|e| format!("cannot read {name}: {e}"))?
        .ok_or_else(|| format!("{name} exceeds {limit} bytes"))
}

pub fn read(input: &Input, plan: &Plan, plan_digest: &str) -> Result<Inputs> {
    let raw = read_file(input.evidence.as_deref(), MAX_BUNDLE, "evidence")?;
    let signature = read_file(input.signature.as_deref(), 64, "signature")?;
    UnparsedPublicKey::new(&ED25519, plan.public_key)
        .verify(&raw, &signature)
        .map_err(|_| "invalid runner signature")?;
    let bundle: Bundle =
        serde_json::from_slice(&raw).map_err(|e| format!("invalid signed evidence: {e}"))?;
    bundle.validate(plan, plan_digest)
}

impl Bundle {
    fn validate(self, plan: &Plan, plan_digest: &str) -> Result<Inputs> {
        if self.schema != plan.schema
            || self.base != plan.base
            || self.candidate != plan.candidate
            || self.runner_sha256 != plan.runner_sha256
            || self.plan_sha256 != plan_digest
        {
            return Err("stale revision, runner, schema or effective plan".into());
        }
        let count = self.runs.len();
        let runs: BTreeMap<_, _> = self
            .runs
            .into_iter()
            .map(|run| (run.id.clone(), run))
            .collect();
        let required: BTreeSet<_> = plan.jobs.iter().map(|job| &job.id).collect();
        if count != runs.len() || required != runs.keys().collect() {
            return Err("missing, duplicate or unrequested native job".into());
        }
        let mut tests = BTreeMap::new();
        for suite in self.tests {
            if plan.tests.get(&suite.suite) != Some(&suite.policy_sha256)
                || tests.insert(suite.suite, suite).is_some()
            {
                return Err("duplicate or untrusted test suite".into());
            }
        }
        if tests.len() != plan.tests.len() {
            return Err("missing required test evidence".into());
        }
        Ok(Inputs { runs, tests })
    }
}

impl Run {
    pub fn validate(&self, job: &Job) -> Result<()> {
        if self.engine != job.engine
            || self.version != job.version
            || self.config_sha256 != job.config_sha256
            || self.scope_sha256 != job.scope_sha256
        {
            return Err("wrong engine, version, native configuration or scope".into());
        }
        super::typescript::verify(job, self.typescript.as_ref(), MAX_OUTPUT)?;
        if (job.engine == Engine::Clippy) != self.cargo_inventory.is_some()
            || self
                .cargo_inventory
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > MAX_OUTPUT)
        {
            return Err("missing, oversized or unrequested Cargo target inventory".into());
        }
        if self.elapsed_ms >= job.timeout_ms
            || self.stdout.len() > MAX_OUTPUT
            || self.stdout.is_empty()
        {
            return Err("job timed out or output is empty or over budget".into());
        }
        if !self
            .workspace
            .strip_prefix('/')
            .is_some_and(crate::committed::safe_path)
        {
            return Err("expected an absolute isolated job root".into());
        }
        Ok(())
    }

    fn local<'a>(&self, value: &'a str) -> Result<&'a str> {
        if value.starts_with('/') {
            value
                .strip_prefix(&self.workspace)
                .and_then(|s| s.strip_prefix('/'))
                .ok_or_else(|| "tool path leaves its workspace".into())
        } else {
            Ok(value.strip_prefix("./").unwrap_or(value))
        }
    }

    pub fn oxlint_file(&self, job: &Job, value: &str, config: bool) -> Result<String> {
        if !config {
            return self.file(job, value);
        }
        let local = self.local(value)?;
        if !self
            .typescript
            .as_ref()
            .is_some_and(|inspection| inspection.contains(local))
        {
            return Err(format!(
                "unverified TypeScript project diagnostic at {local:?}"
            ));
        }
        Ok(job.relative(local))
    }

    pub fn file(&self, job: &Job, value: &str) -> Result<String> {
        let local = self.local(value)?;
        if job
            .files
            .binary_search_by(|path| path.as_str().cmp(local))
            .is_err()
        {
            return Err(format!("diagnostic outside required scope: {local:?}"));
        }
        Ok(job.relative(local))
    }
}
