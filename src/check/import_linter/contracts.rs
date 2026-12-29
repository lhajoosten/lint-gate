//! Parse only the built-in contract types we can explain and validate.
//! Import Linter owns the analysis. This module checks the reported witnesses
//! against the exact names, direction and scope declared in trusted TOML.
use super::named::{inside, module_name};
use super::{Job, Result, Severity, module_path};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Project {
    tool: Tool,
}

#[derive(Deserialize)]
struct Tool {
    importlinter: Contracts,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contracts {
    root_package: String,
    #[serde(default)]
    pub include_external_packages: bool,
    contracts: Vec<Contract>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Contract {
    Layers {
        name: String,
        id: Option<String>,
        layers: Vec<String>,
    },
    Protected {
        name: String,
        id: Option<String>,
        protected_modules: Vec<String>,
        allowed_importers: Vec<String>,
    },
    Forbidden {
        name: String,
        id: Option<String>,
        source_modules: Vec<String>,
        forbidden_modules: Vec<String>,
        #[serde(default)]
        allow_indirect_imports: bool,
    },
}

impl Contract {
    pub fn name(&self) -> &str {
        match self {
            Self::Layers { name, .. }
            | Self::Forbidden { name, .. }
            | Self::Protected { name, .. } => name,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Layers { id, .. } | Self::Forbidden { id, .. } | Self::Protected { id, .. } => {
                id.as_deref().unwrap_or(self.name())
            }
        }
    }

    fn modules(&self) -> Result<(&[String], &[String])> {
        match self {
            Self::Layers { layers, .. } if layers.len() >= 2 => Ok((layers, &[])),
            Self::Forbidden {
                source_modules,
                forbidden_modules,
                ..
            } if !source_modules.is_empty() && !forbidden_modules.is_empty() => {
                Ok((source_modules, forbidden_modules))
            }
            Self::Protected { protected_modules, allowed_importers, .. }
                if !protected_modules.is_empty() => Ok((protected_modules,allowed_importers)),
            _ => Err("expected at least two layers, protected modules or nonempty source and target modules".into()),
        }
    }

    fn validate(&self, job: &Job, package: &str, external: bool) -> Result<()> {
        let external = external && matches!(self, Self::Forbidden { .. });
        let (sources, targets) = self.modules()?;
        distinct(sources.iter().chain(targets))?;
        for name in sources
            .iter()
            .chain(targets.iter().filter(|n| !external || inside(n, package)))
        {
            module_path(job, name, package)?;
        }
        Ok(())
    }

    pub fn permits_witness(&self, from: &str, to: &str, length: usize) -> bool {
        match self {
            Self::Protected {
                protected_modules,
                allowed_importers,
                ..
            } => {
                length == 2
                    && protected_modules.iter().any(|name| name == to)
                    && !inside(from, to)
                    && !allowed_importers.iter().any(|name| inside(from, name))
            }
            Self::Layers { layers, .. } => {
                let position = |value: &str| layers.iter().position(|m| m == value);
                matches!((position(from),position(to)),(Some(a),Some(b)) if a>b)
            }
            Self::Forbidden {
                source_modules,
                forbidden_modules,
                allow_indirect_imports,
                ..
            } => {
                source_modules.iter().any(|m| m == from)
                    && forbidden_modules.iter().any(|m| m == to)
                    && (!allow_indirect_imports || length == 2)
            }
        }
    }
}

fn distinct<'a>(names: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for name in names {
        if !module_name(name) || !seen.insert(name) || seen.len() > 128 {
            return Err("invalid or duplicate Python contract module".into());
        }
    }
    for (a, b) in seen.iter().zip(seen.iter().skip(1)) {
        if inside(b, a) {
            return Err("overlapping Python contract modules".into());
        }
    }
    Ok(())
}

impl Contracts {
    pub fn compile(job: &mut Job, paths: &[String]) -> Result<Self> {
        let project: Project = toml::from_str(&job.config)
            .map_err(|error| format!("invalid Import Linter TOML: {}", error.message()))?;
        let native = project.tool.importlinter;
        let package = job.python_package()?;
        if paths != [package]
            || native.root_package != package
            || !(1..=128).contains(&native.contracts.len())
        {
            return Err(
                "require a complete Python package and 1..128 matching native contracts".into(),
            );
        }
        let rules = native.rules(job, package)?;
        if !job.rules.is_empty() && job.rules != rules {
            return Err("require all native contract IDs at error severity".into());
        }
        job.rules = rules;
        Ok(native)
    }

    fn rules(&self, job: &Job, package: &str) -> Result<BTreeMap<String, Severity>> {
        let mut names = BTreeSet::new();
        let mut rules = BTreeMap::new();
        for contract in &self.contracts {
            let name = contract.name();
            let id = contract.id();
            if !valid_label(name)
                || !valid_label(id)
                || !names.insert(name)
                || rules.insert(id.to_owned(), Severity::Error).is_some()
            {
                return Err("invalid or duplicate native Python contract ID or name".into());
            }
            contract.validate(job, package, self.include_external_packages)?;
        }
        Ok(rules)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.contracts.iter().map(Contract::name)
    }

    pub fn find(&self, name: &str) -> Result<&Contract> {
        self.contracts
            .iter()
            .find(|c| c.name() == name)
            .ok_or_else(|| "unknown native contract".into())
    }
}

fn valid_label(label: &str) -> bool {
    (1..=160).contains(&label.len())
        && label.trim() == label
        && !label.chars().any(char::is_control)
}
