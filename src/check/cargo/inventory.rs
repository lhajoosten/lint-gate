//! Cargo can emit build-finished with exit 101 while skipping dependents of
//! a linting failure. Bind observations to the workspace targets independently
//! listed by cargo metadata --no-deps, including non-library targets.
use super::{Job, Result, Run, Target, decode};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Workspace {
    version: u32,
    workspace_root: String,
    workspace_members: Vec<String>,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    manifest_path: String,
    targets: Vec<Target>,
}

pub(super) struct Inventory {
    targets: BTreeMap<String, BTreeMap<Target, bool>>,
}

impl Workspace {
    fn members(&self, run: &Run) -> Result<BTreeSet<&String>> {
        let members = self.workspace_members.iter().collect::<BTreeSet<_>>();
        if self.workspace_members.len() != members.len()
            || self.version != 1
            || self.workspace_root != run.workspace
            || self.packages.is_empty()
            || members.len() != self.packages.len()
        {
            return Err("invalid Cargo workspace inventory".into());
        }
        Ok(members)
    }
}

impl Inventory {
    pub fn new(job: &Job, run: &Run, tree: &std::path::Path) -> Result<Self> {
        let data: Workspace = decode(
            run.cargo_inventory
                .as_deref()
                .ok_or("missing Cargo target inventory")?,
        )?;
        let mut members = data.members(run)?;
        crate::check::manifest::account(
            job,
            run,
            tree,
            data.packages.iter().map(|p| p.manifest_path.as_str()),
        )?;
        let mut targets = BTreeMap::new();
        for package in &data.packages {
            if package.id.is_empty() || !members.remove(&package.id) {
                return Err("duplicate or unknown workspace member".into());
            }
            let entries = package.entries(job, run)?;
            targets.insert(package.id.clone(), entries);
        }
        Ok(Self { targets })
    }

    pub fn observe(&mut self, package: &str, target: &Target, run: &Run) -> Result<bool> {
        if let Some(items) = self.targets.get_mut(package) {
            let seen = items
                .get_mut(target)
                .ok_or("unexpected Cargo workspace target")?;
            *seen = true;
            return Ok(true);
        }
        if package.is_empty() || target.src_path.starts_with(&format!("{}/", run.workspace)) {
            return Err("unmapped local Cargo artifact".into());
        }
        // Third-party compiler artifacts do not count as a workspace observation.
        Ok(false)
    }

    pub fn missing(&self, job: &Job, run: &Run) -> Result<Option<String>> {
        let mut skipped = self
            .targets
            .values()
            .flat_map(|entries| entries.iter())
            .filter(|(_, seen)| !**seen)
            .map(|(target, _)| run.file(job, &target.src_path))
            .collect::<Result<Vec<_>>>()?;
        if skipped.is_empty() {
            return Ok(None);
        }
        skipped.sort();
        let count = skipped.len();
        skipped.truncate(8);
        Ok(Some(format!(
            "Clippy skipped {count} required Cargo target(s): {}",
            skipped.join(", ")
        )))
    }
}

impl Package {
    fn entries(&self, job: &Job, run: &Run) -> Result<BTreeMap<Target, bool>> {
        if self.targets.is_empty() {
            return Err("missing workspace targets".into());
        }
        let mut entries = BTreeMap::new();
        for target in &self.targets {
            if !target.src_path.starts_with('/')
                || target.name.is_empty()
                || target.kind.is_empty()
                || entries.insert(target.clone(), false).is_some()
            {
                return Err("invalid or duplicate Cargo target".into());
            }
            run.file(job, &target.src_path)?;
        }
        Ok(entries)
    }
}
