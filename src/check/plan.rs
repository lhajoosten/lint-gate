//! Build a deterministic manifest from the trusted base and committed candidate.
use super::import_linter::Contracts;
use super::profile::{Effective, Profile};
use super::{Engine, Result, digest, hex, identifier};
use crate::committed::{self, Pair, Reader, Tree, safe_path};
use crate::github::repository;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const POLICY: &str = ".lint-gate/check.json";
const MAX_CONFIG: u64 = 512 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: u32,
    public_key: String,
    runner_sha256: String,
    #[serde(default)]
    engines: Vec<Native>,
    #[serde(default)]
    architecture: Vec<Profile>,
    #[serde(default)]
    tests: Vec<Test>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Native {
    id: String,
    engine: Engine,
    root: String,
    paths: Vec<String>,
    config: Option<String>,
    #[serde(default)]
    type_aware: bool,
    #[serde(default)]
    rules: Vec<Mapping>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    id: String,
    severity: Severity,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Warn,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Test {
    Coverage,
    Http,
    Adapter,
}

impl Test {
    pub fn path(self) -> &'static str {
        match self {
            Self::Coverage => ".lint-gate-coverage.json",
            Self::Http => ".lint-gate/http-contract.json",
            Self::Adapter => ".lint-gate/adapter-contract.json",
        }
    }
}

#[derive(Serialize)]
#[cfg_attr(feature = "tui", derive(Deserialize), serde(deny_unknown_fields))]
pub struct Job<S = &'static str> {
    pub id: String,
    pub engine: Engine,
    pub version: S,
    pub root: String,
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cargo_manifests: Vec<String>,
    pub rules: BTreeMap<String, Severity>,
    pub type_aware: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_coverage: Option<S>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tsrs_version: Option<S>,
    pub timeout_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_path: Option<String>,
    pub config: String,
    pub config_sha256: String,
    pub scope_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Effective<S>>,
    // Parsed once from the exact config already bound to this plan.
    #[serde(skip)]
    pub contracts: Option<Contracts>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "tui", derive(Deserialize), serde(deny_unknown_fields))]
pub struct Plan<S = &'static str> {
    pub schema: u32,
    pub base: String,
    pub candidate: String,
    pub policy_sha256: String,
    pub source: SourcePolicy,
    pub runner_sha256: String,
    pub jobs: Vec<Job<S>>,
    pub tests: BTreeMap<Test, String>,
    pub changed_policies: Vec<String>,
    #[serde(skip)]
    pub public_key: [u8; 32],
}

#[derive(Serialize)]
#[cfg_attr(feature = "tui", derive(Deserialize), serde(deny_unknown_fields))]
pub struct SourcePolicy {
    pub mode: crate::Mode,
    config_sha256: String,
    baseline_sha256: Option<String>,
    scoring_version: u32,
    legacy_dependency_cruiser: bool,
}

impl SourcePolicy {
    fn read(inputs: &mut Reader, base: &Tree, dir: &Path) -> Result<Self> {
        use crate::policy::{self, Baseline, Mode, Policy};
        inputs.copy_policy(base, dir)?;
        let path = dir.join(policy::CONFIG_FILE);
        let source = Policy::load(&path).map_err(|e| e.message)?;
        if source.mode == Mode::ReportOnly {
            return Err("check requires strict or baseline source policy".into());
        }
        let config_sha256 = digest(&std::fs::read(path).map_err(|e| e.to_string())?);
        let baseline_sha256 = if source.mode == Mode::Baseline {
            let path = dir.join(policy::BASELINE_FILE);
            Baseline::read(&path).map_err(|e| e.message)?;
            Some(digest(&std::fs::read(path).map_err(|e| e.to_string())?))
        } else {
            None
        };
        Ok(Self {
            mode: source.mode,
            config_sha256,
            baseline_sha256,
            scoring_version: crate::SCORING_VERSION,
            legacy_dependency_cruiser: source.architecture.is_some(),
        })
    }
}

struct Context<'a> {
    inputs: &'a mut Reader,
    root: &'a Path,
    trees: &'a Pair,
    files: BTreeSet<String>,
    protected: BTreeSet<String>,
}

fn load_policy(inputs: &mut Reader, base: &Tree) -> Result<(Policy, String)> {
    let raw = inputs.required(base, POLICY, MAX_CONFIG)?;
    let policy: Policy =
        serde_json::from_slice(&raw).map_err(|e| format!("invalid {POLICY}: {e}"))?;
    if policy.schema != 1 || policy.engines.len() + policy.architecture.len() > 32 {
        return Err("check schema 1 supports at most 32 required engines".into());
    }
    Ok((policy, digest(&raw)))
}

impl Policy {
    fn signer(&self) -> Result<[u8; 32]> {
        let public_key = hex(&self.public_key)?;
        if public_key == [0; 32] || hex::<32>(&self.runner_sha256)? == [0; 32] {
            return Err("unconfigured evidence signing key or runner digest".into());
        }
        Ok(public_key)
    }
}

pub fn compile(root: &Path, trees: &Pair, dir: &Path) -> Result<Plan> {
    committed::read(root, |store| compile_inputs(root, trees, dir, store))
}

fn compile_inputs(root: &Path, trees: &Pair, dir: &Path, inputs: &mut Reader) -> Result<Plan> {
    let (policy, policy_sha256) = load_policy(inputs, &trees.base)?;
    let public_key = policy.signer()?;
    let source = SourcePolicy::read(inputs, &trees.base, dir)?;
    let mut context = Context {
        inputs,
        root,
        trees,
        files: trees.candidate.inventory()?,
        protected: BTreeSet::from([
            POLICY.to_owned(),
            crate::policy::NESTED_CONFIG.into(),
            crate::policy::NESTED_BASELINE.into(),
            crate::policy::CONFIG_FILE.into(),
            crate::policy::BASELINE_FILE.into(),
        ]),
    };
    let jobs = context.jobs(policy.engines, policy.architecture)?;

    let tests = context.tests(policy.tests)?;
    if jobs.is_empty() && tests.is_empty() {
        return Err("no required engine or test suite".into());
    }
    let changed_policies = context.changes(&jobs)?;
    Ok(Plan {
        schema: 1,
        base: trees.base.revision.clone(),
        candidate: trees.candidate.revision.clone(),
        policy_sha256,
        source,
        runner_sha256: policy.runner_sha256,
        public_key,
        jobs,
        tests,
        changed_policies,
    })
}

fn validate_jobs(jobs: &[Job]) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut inputs = BTreeSet::new();
    for job in jobs {
        if !identifier(&job.id) || !seen.insert(&job.id) || job.files.is_empty() {
            return Err(format!("invalid, duplicate or empty job {:?}", job.id));
        }
        for file in &job.files {
            if !inputs.insert((job.engine, job.relative(file))) {
                return Err(format!("overlapping engine scopes at {file}"));
            }
        }
    }
    // Grimp omits imports it cannot resolve. Use the existing type check for
    // resolution coverage, never a second Python dependency scanner.
    for (engine, file) in &inputs {
        if *engine == Engine::ImportLinter && !inputs.contains(&(Engine::Ty, file.clone())) {
            return Err(format!(
                "Import Linter requires ty resolution coverage for {file}"
            ));
        }
    }
    Ok(())
}

impl Job {
    // Implicit native configs can alter which files or types an engine sees.
    // They are not equivalent to explicit --config files copied from the base.
    fn implicit_config(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        match self.engine {
            Engine::Oxlint if self.type_aware => ["tsconfig", "jsconfig"]
                .iter()
                .any(|p| name.starts_with(p) && name.ends_with(".json")),
            Engine::Clippy | Engine::CargoMetadata => {
                matches!(
                    name,
                    "clippy.toml" | ".clippy.toml" | "rust-toolchain.toml" | "rust-toolchain"
                ) || path.ends_with(".cargo/config")
                    || path.ends_with(".cargo/config.toml")
            }
            _ => false,
        }
    }

    pub fn relative(&self, file: &str) -> String {
        if self.root == "." {
            file.to_owned()
        } else {
            format!("{}/{file}", self.root)
        }
    }

    fn new(
        id: String,
        engine: Engine,
        root: String,
        files: Vec<String>,
        config: String,
    ) -> Result<Self> {
        let scope = serde_json::to_vec(&(&root, &files)).map_err(|e| e.to_string())?;
        Ok(Self {
            id,
            engine,
            version: engine.version(),
            root,
            files,
            cargo_manifests: Vec::new(),
            type_aware: false,
            type_coverage: None,
            tsrs_version: None,
            timeout_ms: if engine == Engine::Clippy {
                1_800_000
            } else {
                120_000
            },
            config_path: None,
            config_sha256: digest(config.as_bytes()),
            scope_sha256: digest(&scope),
            config,
            rules: BTreeMap::new(),
            profile: None,
            contracts: None,
        })
    }

    pub fn python_package(&self) -> Result<&str> {
        let name = self
            .files
            .first()
            .and_then(|f| f.split_once('/'))
            .map(|(name, _)| name)
            .ok_or("Import Linter expects a top-level package")?;
        if !super::profile::python_name(name)
            || self
                .files
                .binary_search(&format!("{name}/__init__.py"))
                .is_err()
            || self
                .files
                .iter()
                .any(|f| !belongs(f, name) || !f.ends_with(".py"))
        {
            return Err(
                "Import Linter requires one regular Python package without stub inputs".into(),
            );
        }
        super::import_linter::validate_modules(self)?;
        Ok(name)
    }

    fn map_rules(&mut self, rules: Vec<Mapping>) -> Result<()> {
        for mapping in rules {
            if mapping.id.is_empty()
                || mapping.id.len() > 160
                || mapping.id.chars().any(char::is_control)
                || self.rules.insert(mapping.id, mapping.severity).is_some()
            {
                return Err("invalid or duplicate native rule ID".into());
            }
        }
        if self.rules.is_empty() {
            return Err(format!("{} needs a reviewed native severity map", self.id));
        }
        Ok(())
    }

    pub fn effective(&self) -> Result<&Effective> {
        self.profile
            .as_ref()
            .ok_or_else(|| "missing profile".into())
    }
}

impl Context<'_> {
    fn jobs(&mut self, engines: Vec<Native>, profiles: Vec<Profile>) -> Result<Vec<Job>> {
        let mut jobs = Vec::new();
        for spec in engines {
            jobs.push(self.native(spec)?);
        }
        for profile in profiles {
            jobs.push(self.architecture(profile)?);
        }
        jobs.sort_by(|a, b| a.id.cmp(&b.id));
        validate_jobs(&jobs)?;
        Ok(jobs)
    }

    fn tests(&mut self, tests: Vec<Test>) -> Result<BTreeMap<Test, String>> {
        let mut policies = BTreeMap::new();
        for test in tests {
            let bytes = self
                .inputs
                .required(&self.trees.base, test.path(), 4 * 1024 * 1024)?;
            match test {
                Test::Coverage => crate::coverage::validate_required(&bytes)?,
                Test::Adapter => crate::contracts::validate_required(&bytes, false)?,
                Test::Http => crate::contracts::validate_required(&bytes, true)?,
            }
            self.protected.insert(test.path().into());
            if policies.insert(test, digest(&bytes)).is_some() {
                return Err("duplicate test suite".into());
            }
        }
        Ok(policies)
    }

    fn changes(&mut self, jobs: &[Job]) -> Result<Vec<String>> {
        let diff = repository::output(
            self.root,
            &[
                "diff-tree",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "-r",
                "--name-only",
                "-z",
                &self.trees.base.revision,
                &self.trees.candidate.revision,
            ],
        )
        .map_err(|e| e.to_string())?;
        if !diff.status.success() {
            return Err("cannot compare protected inputs".into());
        }
        let paths = std::str::from_utf8(&diff.stdout).map_err(|_| "non-UTF-8 Git path")?;
        for name in paths.split_terminator('\0') {
            if jobs.iter().any(|job| job.implicit_config(name)) {
                return Err(format!(
                    "implicit native configuration changed at {name:?}; review and pin the new environment before relying on its results"
                ));
            }
        }
        super::manifest::review(self.inputs, self.trees, jobs, paths)?;
        Ok(paths
            .split_terminator('\0')
            .filter(|s| self.protected.contains(*s))
            .map(str::to_owned)
            .collect())
    }

    fn selection(&self, engine: Engine, root: &str, paths: &[String]) -> Result<Vec<String>> {
        let prefix = selection_prefix(root, paths)?;
        let mut selected = BTreeSet::new();
        for path in paths {
            if path != "." && !safe_path(path) {
                return Err(format!("unsafe selection {path:?}"));
            }
            let before = selected.len();
            for file in self.files.iter().filter_map(|s| s.strip_prefix(&prefix)) {
                if engine.accepts(file) && belongs(file, path) && !selected.insert(file.to_owned())
                {
                    return Err(format!("overlapping paths in {root}: {file}"));
                }
            }
            if selected.len() == before {
                return Err(format!("no matching engine input for {root}/{path}"));
            }
        }
        Ok(selected.into_iter().collect())
    }

    fn native_config(&mut self, spec: &Native) -> Result<String> {
        if spec.type_aware && spec.engine != Engine::Oxlint {
            return Err("type_aware is exclusive to Oxlint".into());
        }
        match (&spec.engine, &spec.config) {
            (Engine::Clippy, None) if spec.paths == ["."] => Ok(String::new()),
            (
                Engine::Oxlint | Engine::Eslint | Engine::Ruff | Engine::Ty | Engine::ImportLinter,
                Some(path),
            ) if safe_path(path) => {
                let bytes = self.inputs.required(&self.trees.base, path, MAX_CONFIG)?;
                self.protected.insert(path.clone());
                String::from_utf8(bytes).map_err(|_| "native config must be UTF-8".into())
            }
            _ => Err(format!(
                "invalid engine, scope or native config for {}",
                spec.id
            )),
        }
    }

    fn python_config(&self, job: &Job) -> Result<()> {
        let project = job
            .config_path
            .as_deref()
            .and_then(|path| path.rsplit('/').next())
            == Some("pyproject.toml");
        let data: toml::Table = toml::from_str(&job.config)
            .map_err(|e| format!("{}: invalid native TOML: {}", job.id, e.message()))?;
        let key = if job.engine == Engine::Ty {
            "ty"
        } else {
            "ruff"
        };
        let settings = if project {
            if job.config_path.as_ref() != Some(&job.relative("pyproject.toml")) {
                return Err("select the pyproject.toml at the Ruff or ty job root".into());
            }
            if job.engine == Engine::Ty && self.files.contains(&job.relative("ty.toml")) {
                return Err("a competing ty.toml can override the required pyproject.toml".into());
            }
            data.get("tool")
                .and_then(|tools| tools.get(key))
                .and_then(toml::Value::as_table)
                .ok_or_else(|| format!("pyproject.toml needs [tool.{key}] for {}", job.id))?
        } else {
            &data
        };
        if job.engine == Engine::Ty {
            super::type_coverage::ty_config(settings)?;
        }
        if job.engine == Engine::Ruff && settings.contains_key("extend") {
            return Err(
                "Ruff configuration inheritance needs a reviewed self-contained base config".into(),
            );
        }
        Ok(())
    }

    fn project_scope(&self, job: &mut Job, paths: &[String]) -> Result<()> {
        if job.type_aware || job.engine == Engine::Ty {
            job.type_coverage = Some(super::type_coverage::CONTRACT);
        }
        if job.type_aware {
            super::typescript::scope(job, &self.files)?;
            job.tsrs_version = Some(super::typescript::VERSION);
        }
        if job.engine == Engine::Clippy {
            job.cargo_manifests = self.selection(Engine::CargoMetadata, &job.root, paths)?;
            if !job.cargo_manifests.iter().any(|name| name == "Cargo.toml") {
                return Err("Clippy needs Cargo.toml at the selected workspace root".into());
            }
        }
        Ok(())
    }

    fn native(&mut self, spec: Native) -> Result<Job> {
        let engine = spec.engine;
        let config = self.native_config(&spec)?;
        let files = self.selection(engine, &spec.root, &spec.paths)?;
        let mut job = Job::new(spec.id, engine, spec.root, files, config)?;
        job.type_aware = spec.type_aware;
        self.project_scope(&mut job, &spec.paths)?;
        job.config_path = spec.config;
        if matches!(engine, Engine::Ruff | Engine::Ty) {
            self.python_config(&job)?;
        }
        if engine != Engine::ImportLinter || !spec.rules.is_empty() {
            job.map_rules(spec.rules)?;
        }
        if engine == Engine::ImportLinter {
            job.contracts = Some(Contracts::compile(&mut job, &spec.paths)?);
        }
        Ok(job)
    }

    fn architecture(&self, profile: Profile) -> Result<Job> {
        let engine = profile.engine;
        let id = profile.id.clone();
        let root = profile.root.clone();
        let policy = profile.compile()?;
        let selector = policy.package.as_deref().unwrap_or(".");
        let files = self.selection(engine, &root, &[selector.into()])?;
        let mut job = Job::new(id, engine, root, files, policy.config(engine))?;
        policy.check_coverage(&job)?;
        if engine == Engine::ImportLinter {
            job.python_package()?;
        }
        job.profile = Some(policy);
        Ok(job)
    }
}

fn belongs(file: &str, path: &str) -> bool {
    path == "." || file == path || file.strip_prefix(path).is_some_and(|s| s.starts_with('/'))
}

fn selection_prefix(root: &str, paths: &[String]) -> Result<String> {
    if (root != "." && !safe_path(root)) || paths.is_empty() || paths.len() > 64 {
        return Err("specify one repository root and 1..64 file or directory paths".into());
    }
    Ok(if root == "." {
        String::new()
    } else {
        format!("{root}/")
    })
}
