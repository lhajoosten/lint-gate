//! Import Linter 2.18 has no JSON reporter. Accept only the complete --no-logo
//! output for supported, warning-free contracts. A generic exit 1 is ambiguous.
mod contracts;
mod named;
use super::Result;
use super::evidence::Run;
use super::native::source;
use super::plan::{Job, Severity};
use super::profile::{CYCLES, Edge};
use super::report::Finding;
pub(super) use contracts::Contracts;
use std::path::Path;

pub fn parse(job: &Job, run: &Run, tree: &Path) -> Result<Vec<Finding>> {
    let lines = run
        .stdout
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.bytes().all(|b| b == b'-'))
        .collect::<Vec<_>>();
    let mut input = lines.as_slice();
    if job.profile.is_none() {
        return named::parse(job, run, tree, &mut input);
    }
    let policy = job.effective()?;
    let package = policy.package.as_deref().ok_or("missing package")?;
    check_init(job, tree, package)?;
    let names = std::iter::once(CYCLES).chain(policy.denied.keys().map(String::as_str));
    let dependencies = header(&mut input, job.files.len(), false)?;
    let broken = statuses(&mut input, names, run.exit_code)?;
    let findings = witnesses(&mut input, job, tree, package, broken)?;
    if !input.is_empty() || (dependencies == 0 && !findings.is_empty()) {
        return Err("unrecognized Import Linter output or incomplete graph".into());
    }
    Ok(findings)
}

/// Grimp can omit namespace packages and Python can shadow modules with packages.
/// Require each importable name in the selected tree to resolve to a single file.
pub(super) fn validate_modules(job: &Job) -> Result<()> {
    for file in &job.files {
        let stem = file.strip_suffix(".py").ok_or("expected Python source")?;
        if stem.contains('.') || !named::module_name(&stem.replace('/', ".")) {
            return Err(format!("invalid Python module name {file:?}"));
        }
        let (parent, name) = stem.rsplit_once('/').ok_or("missing Python package")?;
        // Grimp stops at the first missing initializer. Check the enclosing
        // package of every module, including each initializer itself. The
        // external-module count in the native summary can mask omitted files.
        let owner = if name == "__init__" {
            parent.rsplit_once('/').map(|(owner, _)| owner)
        } else {
            Some(parent)
        };
        if let Some(owner) = owner
            && job
                .files
                .binary_search(&format!("{owner}/__init__.py"))
                .is_err()
        {
            return Err(format!("unsupported namespace package {owner:?}"));
        }
        if name == "__init__" && job.files.binary_search(&format!("{parent}.py")).is_ok() {
            return Err(format!("ambiguous Python module {parent:?}"));
        }
    }
    Ok(())
}

fn check_init(job: &Job, tree: &Path, package: &str) -> Result<()> {
    let init = job.relative(&format!("{package}/__init__.py"));
    if source(tree, &init)?
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim().starts_with('#'))
    {
        return Err("unmapped code in root __init__.py".into());
    }
    Ok(())
}

fn witnesses(
    input: &mut &[&str],
    job: &Job,
    tree: &Path,
    package: &str,
    broken: Vec<&str>,
) -> Result<Vec<Finding>> {
    let policy = job.effective()?;
    let mut findings = Vec::new();
    for rule in broken {
        expect(input, rule)?;
        if rule == CYCLES {
            findings.extend(cycles(input, job, package)?);
        } else {
            findings.extend(edges(
                input,
                job,
                package,
                rule,
                &policy.denied[rule],
                tree,
            )?);
        }
    }
    Ok(findings)
}

fn next<'a>(input: &mut &[&'a str]) -> Result<&'a str> {
    let (line, rest) = input
        .split_first()
        .ok_or("truncated Import Linter output")?;
    *input = rest;
    Ok(line)
}

fn expect(input: &mut &[&str], expected: &str) -> Result<()> {
    if next(input)? != expected {
        return Err(format!("expected {expected:?} in Import Linter output"));
    }
    Ok(())
}

fn header(input: &mut &[&str], files: usize, external: bool) -> Result<usize> {
    expect(input, "Contracts")?;
    let (observed, deps) = next(input)?
        .strip_prefix("Analyzed ")
        .and_then(|line| line.strip_suffix(" dependencies."))
        .and_then(|line| line.split_once(" files, "))
        .ok_or("invalid Import Linter header")?;
    let count = observed
        .parse::<usize>()
        .map_err(|_| "invalid Python module count")?;
    if count < files || (!external && count != files) {
        return Err("Import Linter module count disagrees".into());
    }
    deps.parse()
        .map_err(|_| "invalid Python dependency count".into())
}

fn statuses<'a>(
    input: &mut &[&str],
    names: impl Iterator<Item = &'a str>,
    exit: i32,
) -> Result<Vec<&'a str>> {
    let mut broken = Vec::new();
    let mut kept = 0;
    for name in names {
        match next(input)?.rsplit_once(' ') {
            Some((id, "KEPT")) if id == name => kept += 1,
            Some((id, "BROKEN")) if id == name => broken.push(name),
            _ => {
                return Err(format!(
                    "missing or unexpected Import Linter contract {name}"
                ));
            }
        }
    }
    expect(
        input,
        &format!("Contracts: {kept} kept, {} broken.", broken.len()),
    )?;
    if exit != i32::from(!broken.is_empty()) {
        return Err("Import Linter status conflicts with contracts".into());
    }
    if !broken.is_empty() {
        expect(input, "Broken contracts")?;
    }
    Ok(broken)
}

fn cycles(input: &mut &[&str], job: &Job, package: &str) -> Result<Vec<Finding>> {
    expect(input, &format!("No cycles are allowed in {package}."))?;
    let count = next(input)?
        .strip_prefix("It could be made acyclic by removing ")
        .and_then(|s| {
            s.strip_suffix(" dependency:")
                .or_else(|| s.strip_suffix(" dependencies:"))
        })
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0 && n <= input.len())
        .ok_or("invalid or truncated cycle witnesses")?;
    let mut findings = Vec::new();
    for _ in 0..count {
        findings.push(cycle_witness(next(input)?, job, package)?);
    }
    Ok(findings)
}

fn cycle_witness(line: &str, job: &Job, package: &str) -> Result<Finding> {
    let (edge, imports) = line
        .strip_prefix("- .")
        .and_then(|s| s.split_once(" ("))
        .ok_or("missing Python cycle edge")?;
    let (from, to) = edge
        .split_once(" -> .")
        .ok_or("invalid Python cycle edge")?;
    let valid_count = imports
        .strip_suffix(" import)")
        .or_else(|| imports.strip_suffix(" imports)"))
        .and_then(|s| s.parse::<usize>().ok())
        .is_some_and(|n| n > 0);
    let policy = job.effective()?;
    if !valid_count
        || from == to
        || !policy.names().any(|n| n == from)
        || !policy.names().any(|n| n == to)
    {
        return Err("unknown package in cycle or invalid import count".into());
    }
    let modules = vec![format!("{package}.{from}"), format!("{package}.{to}")];
    let path = job.relative(&format!("{package}/{from}"));
    let mut item = Finding::new(
        job,
        path,
        CYCLES.into(),
        Severity::Error,
        format!(
            "Import Linter cycle breaker {} ({imports}",
            modules.join(" -> ")
        ),
    )?;
    item.dependency_path = modules;
    Ok(item)
}

fn edges(
    input: &mut &[&str],
    job: &Job,
    package: &str,
    rule: &str,
    edge: &Edge,
    tree: &Path,
) -> Result<Vec<Finding>> {
    let from = format!("{package}.{}", edge.from);
    let to = format!("{package}.{}", edge.to);
    expect(input, &format!("{from} is not allowed to import {to}:"))?;
    let mut findings = Vec::new();
    while input.first().is_some_and(|s| s.starts_with("-   ")) {
        let line = next(input)?;
        let (left, right, lines) = parse_edge(line)?;
        let path = module_path(job, left, &from)?;
        module_path(job, right, &to)?;
        let limit = source(tree, &path)?.lines().count();
        for number in lines.split(", ") {
            let line = number
                .strip_prefix("l.")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|n| (1..=limit).contains(n))
                .ok_or("invalid Python import line")?;
            let mut item = Finding::new(
                job,
                path.clone(),
                rule.into(),
                Severity::Error,
                format!("Forbidden import {left} -> {right}"),
            )?;
            item.line = Some(line);
            item.dependency_path = vec![left.into(), right.into()];
            findings.push(item);
        }
    }
    if findings.is_empty() {
        return Err("missing Python dependency witnesses".into());
    }
    Ok(findings)
}

fn module_path(job: &Job, module: &str, owner: &str) -> Result<String> {
    if !(module == owner || module.starts_with(&format!("{owner}."))) || module.contains('/') {
        return Err("Python edge conflicts with contract".into());
    }
    let stem = module.replace('.', "/");
    let paths = [format!("{stem}.py"), format!("{stem}/__init__.py")];
    let mut matches = paths.iter().filter(|p| job.files.binary_search(p).is_ok());
    let path = matches.next().ok_or("unresolved Python module")?;
    if matches.next().is_some() {
        return Err("ambiguous Python module".into());
    }
    Ok(job.relative(path))
}

fn parse_edge(line: &str) -> Result<(&str, &str, &str)> {
    let (pair, lines) = line
        .strip_prefix("- ")
        .unwrap_or(line)
        .trim_start()
        .strip_suffix(')')
        .and_then(|s| s.split_once(" ("))
        .ok_or("invalid Python import")?;
    let (left, right) = pair
        .split_once(" -> ")
        .ok_or("missing Python import edge")?;
    Ok((left, right, lines))
}
