//! Compile reviewed roles to native contracts. No consumer-supplied regex or code.
use super::{Engine, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum Template {
    #[serde(rename = "clean@1")]
    Clean,
    #[serde(rename = "modular@1")]
    Modular,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Domain,
    Application,
    Adapter,
    Slice,
    Shared,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    name: String,
    role: Role,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub from: String,
    pub to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub template: Template,
    pub engine: Engine,
    pub root: String,
    pub package: Option<String>,
    roles: Vec<Mapping>,
    #[serde(default)]
    forbid: Vec<Edge>,
}

#[derive(Serialize)]
#[cfg_attr(feature = "tui", derive(Deserialize), serde(deny_unknown_fields))]
pub struct Effective<S = &'static str> {
    pub template: Template,
    pub package: Option<String>,
    roles: BTreeMap<String, Role>,
    pub denied: BTreeMap<String, Edge>,
    pub allowed: Vec<Edge>,
    pub cycles: S,
}

pub const CYCLES: &str = "lg_cycles";

impl Profile {
    pub fn compile(self) -> Result<Effective> {
        let cycles = match self.engine {
            Engine::ImportLinter => "package siblings",
            Engine::DependencyCruiser => "resolved modules",
            Engine::CargoMetadata => "workspace crates, including build and dev dependencies",
            _ => return Err("unsupported architecture engine".into()),
        };
        if (self.engine == Engine::ImportLinter) != self.package.is_some()
            || self
                .package
                .as_deref()
                .is_some_and(|name| !python_name(name))
        {
            return Err("only import-linter requires one top-level Python package".into());
        }
        let roles = self.validate_roles()?;
        let mut policy = Effective {
            template: self.template,
            package: self.package,
            roles,
            denied: BTreeMap::new(),
            allowed: Vec::new(),
            cycles,
        };
        policy.expand(self.forbid)?;
        Ok(policy)
    }

    fn validate_roles(&self) -> Result<BTreeMap<String, Role>> {
        if !(2..=16).contains(&self.roles.len()) {
            return Err("map between two and sixteen distinct siblings per profile".into());
        }
        let mut roles = BTreeMap::new();
        for mapping in &self.roles {
            let name = &mapping.name;
            if !super::identifier(name)
                || (self.engine == Engine::ImportLinter && !python_name(name))
                || roles.insert(name.clone(), mapping.role).is_some()
            {
                return Err(format!("invalid or overlapping role mapping {name:?}"));
            }
        }
        let actual: BTreeSet<_> = roles.values().copied().collect();
        let valid = match self.template {
            Template::Clean => {
                actual == BTreeSet::from([Role::Domain, Role::Application, Role::Adapter])
            }
            Template::Modular => {
                actual.contains(&Role::Slice)
                    && actual.is_subset(&BTreeSet::from([Role::Slice, Role::Shared]))
            }
        };
        if !valid {
            return Err("roles do not cover the selected template".into());
        }
        Ok(roles)
    }
}

pub(super) fn python_name(name: &str) -> bool {
    super::identifier(name) && !name.contains('-')
}

fn allowed(from: Role, to: Role) -> bool {
    matches!(
        (from, to),
        (Role::Application, Role::Domain)
            | (Role::Adapter, Role::Application | Role::Domain)
            | (Role::Slice, Role::Shared)
    )
}

impl Effective {
    fn expand(&mut self, extra: Vec<Edge>) -> Result<()> {
        let mut forbidden = BTreeSet::new();
        for Edge { from, to } in extra {
            if from == to
                || !self.roles.contains_key(&from)
                || !self.roles.contains_key(&to)
                || !allowed(self.roles[&from], self.roles[&to])
                || !forbidden.insert((from, to))
            {
                return Err("forbid must remove a distinct, permitted directed edge".into());
            }
        }
        for (from, source) in &self.roles {
            for (to, target) in &self.roles {
                if from == to {
                    continue;
                }
                let edge = Edge {
                    from: from.clone(),
                    to: to.clone(),
                };
                if allowed(*source, *target) && !forbidden.contains(&(from.clone(), to.clone())) {
                    self.allowed.push(edge);
                } else {
                    // Length prefix makes the identifier injective even when names contain '_'.
                    self.denied
                        .insert(format!("lg_{}_{from}_{to}", from.len()), edge);
                }
            }
        }
        Ok(())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.roles.keys().map(String::as_str)
    }

    pub fn config(&self, engine: Engine) -> String {
        match engine {
            Engine::DependencyCruiser => self.cruiser(),
            Engine::ImportLinter => self.import_linter(),
            _ => String::new(),
        }
    }

    fn cruiser(&self) -> String {
        let mut rules = vec![json!({
            "name": CYCLES, "severity": "error", "from": {}, "to": {"circular": true}
        })];
        for (name, edge) in &self.denied {
            rules.push(json!({
                "name": name, "severity": "error",
                "from": {"path": format!("^{}/", edge.from)},
                "to": {"path": format!("^{}/", edge.to)}
            }));
        }
        json!({"forbidden":rules,"options":{"tsPreCompilationDeps":true}}).to_string()
    }

    fn import_linter(&self) -> String {
        let package = self.package.as_deref().expect("validated Python package");
        let mut config = format!(
            "[tool.importlinter]\nroot_package = \"{package}\"\n\
             [[tool.importlinter.contracts]]\nname = \"{CYCLES}\"\n\
             type = \"acyclic_siblings\"\nancestors = [\"{package}\"]\n"
        );
        for (name, Edge { from, to }) in &self.denied {
            config.push_str(&format!(
                "[[tool.importlinter.contracts]]\nname = \"{name}\"\n\
                 type = \"forbidden\"\nsource_modules = [\"{package}.{from}\"]\n\
                 forbidden_modules = [\"{package}.{to}\"]\nallow_indirect_imports = true\n"
            ));
        }
        config
    }
}

impl Effective {
    pub fn check_coverage(&self, job: &super::plan::Job) -> Result<()> {
        if job.engine == Engine::CargoMetadata {
            if !job.files.iter().any(|name| name == "Cargo.toml") {
                return Err("workspace Cargo.toml is required".into());
            }
            return Ok(());
        }
        let mut actual = BTreeSet::new();
        for path in &job.files {
            if let Some(name) = self.owner(path)? {
                actual.insert(name);
            }
        }
        if actual != self.names().collect() {
            return Err(format!(
                "{} has unassigned files or unresolved role mappings",
                job.id
            ));
        }
        Ok(())
    }

    fn owner<'a>(&self, path: &'a str) -> Result<Option<&'a str>> {
        let local = if self.package.is_some() {
            let (_, local) = path.split_once('/').ok_or("expected a Python package")?;
            if local == "__init__.py" {
                return Ok(None);
            }
            if local.ends_with(".pyi") {
                return Err("Import Linter profile does not cover stub files".into());
            }
            local
        } else {
            path
        };
        let (owner, _) = local
            .split_once('/')
            .ok_or_else(|| format!("unassigned profile file {path:?}"))?;
        Ok(Some(owner))
    }
}
