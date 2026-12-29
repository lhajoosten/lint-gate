//! Cargo discovers targets and lint levels through manifests in the source
//! tree. A complete report for a candidate-selected subset is insufficient.
use super::evidence::Run;
use super::native::source;
use super::plan::Job;
use super::{Engine, Result};
use crate::committed::{Pair, Reader};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub fn account<'a>(
    job: &Job,
    run: &Run,
    tree: &Path,
    reported: impl Iterator<Item = &'a str>,
) -> Result<()> {
    let expected = if job.engine == Engine::Clippy {
        &job.cargo_manifests
    } else {
        &job.files
    };
    let mut missing = expected.iter().map(String::as_str).collect::<BTreeSet<_>>();
    for full in reported {
        let local = full
            .strip_prefix(&run.workspace)
            .and_then(|path| path.strip_prefix('/'))
            .ok_or("Cargo manifest outside required workspace")?;
        if !missing.remove(local) {
            return Err(format!(
                "duplicate or unexpected workspace manifest {local:?}"
            ));
        }
    }
    // A virtual workspace manifest describes the build but is not a package.
    if missing.contains("Cargo.toml") {
        let path = job.relative("Cargo.toml");
        let text = source(tree, &path)?;
        let doc: toml::Table =
            toml::from_str(&text).map_err(|e| format!("invalid {path}: {}", e.message()))?;
        if doc.contains_key("workspace")
            && !doc.contains_key("package")
            && !doc.contains_key("project")
        {
            missing.remove("Cargo.toml");
        }
    }
    if let Some(name) = missing.first() {
        return Err(format!(
            "Cargo omitted {} from its workspace; review exclusions and the required root",
            job.relative(name)
        ));
    }
    Ok(())
}

#[derive(Default, Deserialize, PartialEq)]
#[serde(default)]
struct Controls {
    // Listing the candidate targets alone cannot detect an existing library
    // redirected to a different file while its original source remains.
    lib: Option<toml::Table>,
    // Cargo follows local feature definitions transitively even for its
    // default build. Preserve those definitions, ignoring declaration order.
    features: BTreeMap<String, BTreeSet<String>>,
    bin: Vec<toml::Table>,
    test: Vec<toml::Table>,
    bench: Vec<toml::Table>,
    example: Vec<toml::Table>,
    lints: Option<toml::Table>,
    workspace: Workspace,
    #[serde(alias = "project")]
    package: Option<Discovery>,
}

#[derive(Default, Deserialize, PartialEq)]
struct Workspace {
    lints: Option<toml::Table>,
}

#[derive(Default, Deserialize, PartialEq)]
struct Discovery {
    build: Option<toml::Value>,
    autolib: Option<bool>,
    autobins: Option<bool>,
    autotests: Option<bool>,
    autoexamples: Option<bool>,
    autobenches: Option<bool>,
}

fn controls(data: &[u8], path: &str) -> Result<Controls> {
    let text = std::str::from_utf8(data).map_err(|_| format!("non-UTF-8 manifest {path:?}"))?;
    toml::from_str(text).map_err(|e| format!("invalid manifest {path:?}: {}", e.message()))
}

pub fn review(reader: &mut Reader, trees: &Pair, jobs: &[Job], paths: &str) -> Result<()> {
    for path in paths
        .split_terminator('\0')
        .filter(|path| path.rsplit('/').next() == Some("Cargo.toml"))
        .filter(|path| jobs.iter().any(|j| in_scope(j, path)))
    {
        let Some(bytes) = reader.optional(&trees.candidate, path, crate::policy::MAX_FILE_BYTES)?
        else {
            check_removal(jobs, path)?;
            continue;
        };
        let old = reader
            .optional(&trees.base, path, crate::policy::MAX_FILE_BYTES)?
            .unwrap_or_default();
        let mut protected = controls(&old, path)?;
        let current = controls(&bytes, path)?;
        // Adding a package with default discovery expands coverage. Dropping
        // [package] from a workspace root silently detaches its original targets.
        if protected.package.is_none() && current.package.is_some() {
            protected.package = Some(Discovery::default());
        }
        if protected != current {
            return Err(format!(
                "Cargo lint policy, features, package registration or target discovery changed at {path:?}; review and pin the new settings before relying on Clippy"
            ));
        }
    }
    Ok(())
}

fn in_scope(job: &Job, path: &str) -> bool {
    job.engine == Engine::Clippy
        && (job.root == "."
            || path
                .strip_prefix(&job.root)
                .is_some_and(|p| p.starts_with('/')))
}

fn check_removal(jobs: &[Job], path: &str) -> Result<()> {
    let package = path.strip_suffix("Cargo.toml").expect("selected manifest");
    if jobs.iter().filter(|j| in_scope(j, path)).any(|job| {
        job.files
            .iter()
            .any(|file| job.relative(file).starts_with(package))
    }) {
        return Err(format!("removed {path:?} still has Rust sources below it"));
    }
    Ok(())
}
