//! Cargo JSON messages and the resolved workspace crate graph, never a module guess.
mod inventory;
use super::Result;
use super::evidence::Run;
use super::native::{byte_position, decode, source};
use super::plan::{Job, Severity};
use super::profile::CYCLES;
use super::report::{Finding, Outcome};
use inventory::Inventory;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

#[derive(Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum Event {
    CompilerMessage {
        package_id: String,
        target: Target,
        message: Diagnostic,
    },
    CompilerArtifact {
        package_id: String,
        target: Target,
    },
    BuildScriptExecuted {
        package_id: String,
    },
    BuildFinished {
        success: bool,
    },
}

#[derive(Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    name: String,
    kind: Vec<String>,
    src_path: String,
}
#[derive(Deserialize)]
struct Diagnostic {
    level: String,
    code: Code,
    message: String,
    spans: Vec<Span>,
}
#[derive(Deserialize)]
struct Code {
    code: String,
}
#[derive(Deserialize)]
struct Span {
    file_name: String,
    byte_start: usize,
    byte_end: usize,
    line_start: usize,
    line_end: usize,
    is_primary: bool,
}

struct Build {
    inventory: Inventory,
    findings: Vec<Finding>,
    finished: Option<bool>,
    built: bool,
}

pub fn clippy(job: &Job, run: &Run, tree: &Path) -> Result<Outcome> {
    let mut build = Build {
        inventory: Inventory::new(job, run, tree)?,
        findings: Vec::new(),
        finished: None,
        built: false,
    };
    for line in run.stdout.lines() {
        if build.finished.is_some() {
            return Err("data after Cargo build-finished".into());
        }
        build.observe(decode(line)?, job, run, tree)?;
    }
    let findings = finish(build.finished, run.exit_code, build.built, build.findings)?;
    Ok(Outcome {
        findings,
        incomplete: build.inventory.missing(job, run)?,
    })
}

impl Build {
    fn observe(&mut self, event: Event, job: &Job, run: &Run, tree: &Path) -> Result<()> {
        match event {
            Event::CompilerMessage {
                package_id,
                target,
                message,
            } => {
                if !self.inventory.observe(&package_id, &target, run)? {
                    return Err(
                        "diagnostic from a dependency outside the selected workspace".into(),
                    );
                }
                self.findings.extend(message.findings(job, run, tree)?);
            }
            Event::CompilerArtifact { package_id, target } => {
                self.built |= self.inventory.observe(&package_id, &target, run)?;
            }
            Event::BuildScriptExecuted { package_id } if !package_id.is_empty() => (),
            Event::BuildScriptExecuted { .. } => return Err("invalid build-script event".into()),
            Event::BuildFinished { success } => self.finished = Some(success),
        }
        Ok(())
    }
}

fn finish(
    finished: Option<bool>,
    exit_code: i32,
    built: bool,
    findings: Vec<Finding>,
) -> Result<Vec<Finding>> {
    let errors = findings
        .iter()
        .any(|f| f.native_severity == Severity::Error);
    match (finished, exit_code, errors) {
        (Some(true), 0, false) if built => Ok(findings),
        (Some(false), 101, true) => Ok(findings),
        _ => {
            Err("missing Cargo completion, workspace artifact or conflicting Clippy status".into())
        }
    }
}

impl Diagnostic {
    fn level(&self) -> Result<Severity> {
        let severity = match self.level.as_str() {
            "error" => Severity::Error,
            "warning" => Severity::Warn,
            _ => return Err("unexpected compiler diagnostic".into()),
        };
        let code = &self.code.code;
        if code
            .strip_prefix('E')
            .is_some_and(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(format!("compilation failed ({code})"));
        }
        Ok(severity)
    }

    fn findings(self, job: &Job, run: &Run, tree: &Path) -> Result<Vec<Finding>> {
        let severity = self.level()?;
        let code = self.code.code;
        let mut findings = Vec::new();
        for span in self.spans.iter().filter(|s| s.is_primary) {
            let path = run.file(job, &span.file_name)?;
            let text = source(tree, &path)?;
            let start = byte_position(&text, span.byte_start)?;
            let end = byte_position(&text, span.byte_end)?;
            if start.line != span.line_start || end.line != span.line_end {
                return Err("stale Clippy location".into());
            }
            findings.push(
                Finding::new(job, path, code.clone(), severity, self.message.clone())?
                    .located(start, Some(end))?,
            );
        }
        if findings.is_empty() {
            return Err("missing primary compiler location".into());
        }
        Ok(findings)
    }
}

#[derive(Deserialize)]
struct Metadata {
    version: u32,
    workspace_root: String,
    workspace_members: Vec<String>,
    packages: Vec<Package>,
    resolve: Resolve,
}
#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    manifest_path: String,
    source: Option<String>,
}
#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    id: String,
    dependencies: Vec<String>,
    deps: Vec<Dependency>,
}
#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<DependencyKind>,
}
#[derive(Deserialize)]
struct DependencyKind {
    kind: Option<String>,
}

type Graph = BTreeMap<String, BTreeSet<String>>;

pub fn metadata(job: &Job, run: &Run, tree: &Path) -> Result<Vec<Finding>> {
    let data: Metadata = decode(&run.stdout)?;
    if run.exit_code != 0 || data.version != 1 || data.workspace_root != run.workspace {
        return Err("Cargo metadata failed or used a different workspace".into());
    }
    let manifests = data.validate(job, run, tree)?;
    let graph = data.graph()?;
    violations(job, &manifests, &graph)
}

fn violations(
    job: &Job,
    manifests: &BTreeMap<String, String>,
    graph: &Graph,
) -> Result<Vec<Finding>> {
    let profile = job.effective()?;
    let mut findings = Vec::new();
    for (name, edge) in &profile.denied {
        if graph
            .get(&edge.from)
            .is_some_and(|deps| deps.contains(&edge.to))
        {
            let path = vec![edge.from.clone(), edge.to.clone()];
            findings.push(violation(job, manifests, name, path)?);
        }
    }
    for name in graph.keys() {
        if let Some(path) = cycle(name, graph) {
            findings.push(violation(job, manifests, CYCLES, path)?);
        }
    }
    Ok(findings)
}

impl Metadata {
    fn members(&self) -> Result<BTreeSet<&String>> {
        let ids = self.packages.iter().map(|p| &p.id).collect::<BTreeSet<_>>();
        let nodes = self
            .resolve
            .nodes
            .iter()
            .map(|n| &n.id)
            .collect::<BTreeSet<_>>();
        let members = self.workspace_members.iter().collect::<BTreeSet<_>>();
        if ids != nodes
            || ids.len() != self.packages.len()
            || nodes.len() != self.resolve.nodes.len()
            || !members.is_subset(&ids)
            || members.len() != self.workspace_members.len()
        {
            return Err("incomplete or duplicated Cargo graph".into());
        }
        Ok(members)
    }

    fn validate(&self, job: &Job, run: &Run, tree: &Path) -> Result<BTreeMap<String, String>> {
        let members = self.members()?;
        super::manifest::account(
            job,
            run,
            tree,
            self.packages
                .iter()
                .filter(|p| members.contains(&p.id))
                .map(|p| p.manifest_path.as_str()),
        )?;
        let mut manifests = BTreeMap::new();
        for package in &self.packages {
            if members.contains(&package.id) {
                let path = run.file(job, &package.manifest_path)?;
                if manifests.insert(package.name.clone(), path).is_some() {
                    return Err("duplicate workspace crate name".into());
                }
            } else if package.source.is_none() {
                return Err("unmapped local path dependency outside the workspace".into());
            }
        }
        let expected = job.effective()?.names().collect::<BTreeSet<_>>();
        if expected != manifests.keys().map(String::as_str).collect() {
            return Err("workspace membership disagrees with role mappings".into());
        }
        Ok(manifests)
    }

    fn graph(&self) -> Result<Graph> {
        let packages: BTreeMap<_, _> = self.packages.iter().map(|p| (&p.id, &p.name)).collect();
        let members = self.workspace_members.iter().collect::<BTreeSet<_>>();
        let mut graph = Graph::new();
        for node in &self.resolve.nodes {
            let resolved = node.deps.iter().map(|d| &d.pkg).collect::<BTreeSet<_>>();
            if resolved != node.dependencies.iter().collect()
                || node.deps.iter().any(|dep| !dep.valid())
            {
                return Err("inconsistent Cargo dependency inventory".into());
            }
            let mut edges = BTreeSet::new();
            for id in resolved {
                let name = packages.get(id).ok_or("unresolved Cargo package ID")?;
                if members.contains(id) {
                    edges.insert((*name).clone());
                }
            }
            if members.contains(&node.id) {
                graph.insert(packages[&node.id].clone(), edges);
            }
        }
        Ok(graph)
    }
}

impl Dependency {
    fn valid(&self) -> bool {
        !self.dep_kinds.is_empty()
            && self
                .dep_kinds
                .iter()
                .all(|k| matches!(k.kind.as_deref(), None | Some("dev" | "build")))
    }
}

// Report one shortest, stable witness per smallest participating crate.
fn cycle(start: &str, graph: &Graph) -> Option<Vec<String>> {
    let mut queue = VecDeque::from([vec![start.to_owned()]]);
    let mut seen = BTreeSet::from([start.to_owned()]);
    while let Some(path) = queue.pop_front() {
        let node = path.last()?;
        for next in graph.get(node)? {
            if next == start {
                return Some(path.into_iter().chain([next.clone()]).collect());
            }
            if next.as_str() > start && seen.insert(next.clone()) {
                let mut extended = path.clone();
                extended.push(next.clone());
                queue.push_back(extended);
            }
        }
    }
    None
}

fn violation(
    job: &Job,
    manifests: &BTreeMap<String, String>,
    rule: &str,
    path: Vec<String>,
) -> Result<Finding> {
    let message = format!("Forbidden crate dependency path {}", path.join(" -> "));
    let mut finding = Finding::new(
        job,
        manifests[&path[0]].clone(),
        rule.into(),
        Severity::Error,
        message,
    )?;
    finding.dependency_path = path;
    Ok(finding)
}
