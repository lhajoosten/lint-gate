//! Use the same TypeScript backend as Oxlint to resolve JSONC, inherited
//! settings and project roots. This preflight never type-checks a second time.
use super::{Result, native::decode, plan::Job};
use crate::committed::safe_path;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const VERSION: &str = "Version 7.1.1-rc (tsrs 7.1.0-rc.5, microsoft/TypeScript@752806420946)";
pub const CONFIG_ERROR: &str = "typescript(tsconfig-error)";
const ROOT: &str = "tsconfig.json";
const MAX_REFERENCES: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    version: String,
    projects: Vec<Project>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    config: String,
    base: String,
    candidate: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    compiler_options: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    references: Vec<Reference>,
    #[serde(flatten)]
    other: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Reference {
    path: String,
}

pub fn scope(job: &Job, available: &BTreeSet<String>) -> Result<()> {
    if !available.contains(&job.relative(ROOT)) {
        return Err(format!(
            "type-aware Oxlint requires {} at its root",
            job.relative(ROOT)
        ));
    }
    for file in &job.files {
        for (index, _) in file.match_indices('/') {
            let folder = &file[..index];
            for config in [ROOT, "jsconfig.json"] {
                let name = job.relative(&format!("{folder}/{config}"));
                if available.contains(&name) {
                    return Err(format!(
                        "nested TypeScript project {name:?} requires an independent job"
                    ));
                }
            }
        }
    }
    if available.contains(&job.relative("jsconfig.json")) {
        return Err("ambiguous JS and TypeScript project roots".into());
    }
    Ok(())
}

pub fn verify(job: &Job, inspection: Option<&Inspection>, limit: usize) -> Result<()> {
    let projects = match (job.type_aware, inspection) {
        (false, None) => return Ok(()),
        (true, Some(data))
            if data.version == VERSION
                && (1..=1 + MAX_REFERENCES).contains(&data.projects.len()) =>
        {
            &data.projects
        }
        _ => return Err("missing or unexpected TypeScript project inventory".into()),
    };
    let covered = covered_files(job, projects, limit)?;
    if let Some(file) = job.files.iter().find(|file| !covered.contains(*file)) {
        return Err(format!(
            "{} is outside the required TypeScript projects",
            job.relative(file)
        ));
    }
    Ok(())
}

fn covered_files(job: &Job, projects: &[Project], limit: usize) -> Result<BTreeSet<String>> {
    let mut budget = limit;
    let mut expected = BTreeSet::from([ROOT.to_owned()]);
    let mut covered = BTreeSet::new();
    for project in projects {
        if !expected.remove(&project.config) {
            return Err("unexpected or repeated TypeScript project".into());
        }
        let settings = project.compare(&mut budget)?;
        settings.references(&project.config, &mut expected)?;
        for path in settings.files()? {
            if job.files.binary_search(&path).is_ok() {
                settings.checks(&path)?;
                if !covered.insert(path.clone()) {
                    return Err(format!(
                        "ambiguous TypeScript project ownership for {path:?}"
                    ));
                }
            }
        }
    }
    if !expected.is_empty() {
        return Err("missing referenced TypeScript project".into());
    }
    Ok(covered)
}

impl Inspection {
    pub fn contains(&self, name: &str) -> bool {
        self.projects.iter().any(|entry| entry.config == name)
    }
}

impl Project {
    fn compare(&self, budget: &mut usize) -> Result<Settings> {
        *budget = budget
            .checked_sub(self.base.len() + self.candidate.len())
            .ok_or("TypeScript project inventory exceeds input limit")?;
        let base: Settings = decode(&self.base)?;
        let head: Settings = decode(&self.candidate)?;
        if base.compiler_options != head.compiler_options
            || base.references != head.references
            || base.other != head.other
        {
            return Err(format!(
                "effective TypeScript settings changed at {}; review the inherited configuration before relying on type checking",
                self.config
            ));
        }
        if head
            .compiler_options
            .get("noCheck")
            .is_some_and(|v| v != false)
        {
            return Err("type-aware Oxlint requires TypeScript checking".into());
        }
        base.files()?;
        Ok(head)
    }
}

impl Settings {
    fn references(&self, config: &str, expected: &mut BTreeSet<String>) -> Result<()> {
        if self.references.len() > MAX_REFERENCES || (config != ROOT && !self.references.is_empty())
        {
            return Err("only one level of sibling TypeScript projects is supported".into());
        }
        for reference in &self.references {
            let name = reference.path.strip_prefix("./").unwrap_or(&reference.path);
            if !name.starts_with("tsconfig.")
                || !name.ends_with(".json")
                || name.len() <= "tsconfig..json".len()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
                || !expected.insert(name.to_owned())
            {
                return Err("invalid or duplicate TypeScript project reference".into());
            }
        }
        Ok(())
    }

    fn checks(&self, path: &str) -> Result<()> {
        let options = &self.compiler_options;
        if [".js", ".jsx", ".mjs", ".cjs"]
            .iter()
            .any(|suffix| path.ends_with(suffix))
            && !options.get("checkJs").is_some_and(|v| v == true)
        {
            return Err(format!(
                "enable checkJs for selected JavaScript input {path:?}"
            ));
        }
        if [".d.ts", ".d.mts", ".d.cts"]
            .iter()
            .any(|suffix| path.ends_with(suffix))
            && options.get("skipLibCheck").is_some_and(|v| v != false)
        {
            return Err(format!("skipLibCheck omits selected declaration {path:?}"));
        }
        Ok(())
    }

    fn files(&self) -> Result<BTreeSet<String>> {
        let mut files = BTreeSet::new();
        for path in &self.files {
            let name = path
                .strip_prefix("./")
                .ok_or("expected project-relative TypeScript input")?;
            if !safe_path(name) || !files.insert(name.to_owned()) {
                return Err("unsafe or duplicate TypeScript project input".into());
            }
        }
        if files.is_empty() && self.references.is_empty() {
            return Err("empty TypeScript project inventory".into());
        }
        Ok(files)
    }
}
